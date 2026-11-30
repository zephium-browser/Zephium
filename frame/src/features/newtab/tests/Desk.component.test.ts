import "$styles/global.css";
import { createRawSnippet } from "svelte";
import { expect, test, vi } from "vitest";
import { render } from "vitest-browser-svelte";
import { page, userEvent } from "vitest/browser";
import { IS_MAC } from "$shared/platform";
import type { DeskCard } from "$domain/desks";
import Desk from "../components/Desk.svelte";
import type { DeskStage } from "../lib/desk";
import type { FieldAsk } from "../lib/field";

const desks = vi.hoisted(() => ({ all: [] as DeskCard[] }));
vi.mock("$domain/desks", async (original) => ({
  ...(await original<typeof import("$domain/desks")>()),
  desks: {
    ready: true,
    get all() {
      return desks.all;
    },
    get current() {
      return desks.all.find((one) => one.front) ?? null;
    },
    open: vi.fn(async () => ({ ok: true })),
  },
}));
const card = (id: string, extra: Partial<DeskCard> = {}): DeskCard => ({
  id,
  revision: "1",
  name: `Desk ${id}`,
  titled: true,
  requests: [],
  searches: 1,
  pages: 4,
  unreadable: 0,
  empty: false,
  used: Date.now() - 86_400_000,
  front: false,
  ...extra,
});

const search = createRawSnippet(() => ({
  render: () => '<div class="dock"><input aria-label="Search" /></div>',
}));

async function mount(agentRefusal: string | null) {
  const screen = await render(Desk, { search, agentRefusal, docked: true });
  screen.container.style.blockSize = "600px";
  return screen;
}

const asking = () =>
  document.querySelector('[role="radio"][aria-checked="true"]')?.textContent?.trim();
const flip = IS_MAC ? "{Meta>}/{/Meta}" : "{Control>}/{/Control}";
const frame = () => new Promise((done) => requestAnimationFrame(() => setTimeout(done, 0)));

async function mountWithStage({ fresh = false } = {}) {
  await page.viewport(1100, 700);
  let stage: DeskStage | undefined;
  const canvas = createRawSnippet((given: () => DeskStage) => ({
    render: () => "<div></div>",
    setup: () => {
      stage = given();
    },
  }));
  const screen = await render(Desk, { search, canvas, docked: true, fresh, agentRefusal: null });
  screen.container.style.blockSize = "600px";
  await expect.poll(() => stage?.rest ?? 0).toBeGreaterThan(0);
  return { screen, stage: stage! };
}

test("with an agent to ask, the dock's switch turns with ⌘/ and Tab moves on", async () => {
  await page.viewport(1100, 700);
  const screen = await mount(null);
  const input = screen.getByRole("textbox", { name: "Search" });
  await input.click();
  expect(asking()).toBe("Search");

  await userEvent.keyboard(flip);
  expect(asking()).toBe("Agent");
  expect(screen.container.querySelector(".field")?.getAttribute("data-mode")).toBe("agent");
  await expect.element(input).toHaveFocus();
  await userEvent.keyboard(flip);
  expect(asking()).toBe("Search");

  await userEvent.keyboard("{Tab}");
  await expect.element(input).not.toHaveFocus();
  expect(asking()).toBe("Search");
});

test("picking a side of the switch keeps the keyboard in the field", async () => {
  await page.viewport(1100, 700);
  const screen = await mount(null);
  const input = screen.getByRole("textbox", { name: "Search" });
  await input.click();
  await screen.getByRole("radio", { name: "Agent" }).click();
  expect(asking()).toBe("Agent");
  await expect.element(input).toHaveFocus();
});

test("with no agent to ask, the dock stays, its Agent side says why and ⌘/ changes nothing", async () => {
  await page.viewport(1100, 700);
  const screen = await mount("No agent here.");
  const input = screen.getByRole("textbox", { name: "Search" });
  await expect.element(screen.getByRole("radio", { name: "Agent" })).toBeDisabled();
  await expect.poll(() => screen.container.querySelector(".tab")).not.toBeNull();
  expect(screen.container.querySelector(".switch")?.getAttribute("title")).toBe("No agent here.");
  await input.click();
  await userEvent.keyboard(flip);
  expect(screen.container.querySelector(".field")?.getAttribute("data-mode")).toBe("search");
});

test("refusing an available agent returns the field to Search and quiets the Agent side", async () => {
  const screen = await mount(null);
  await screen.getByRole("radio", { name: "Agent" }).click();
  expect(asking()).toBe("Agent");

  await screen.rerender({ agentRefusal: "No agent here." });
  await expect.element(screen.getByRole("radio", { name: "Agent" })).toBeDisabled();
  expect(screen.container.querySelector(".field")?.getAttribute("data-mode")).toBe("search");

  await screen.rerender({ agentRefusal: null });
  await expect.element(screen.getByRole("radio", { name: "Search" })).toBeChecked();
});

test("the field opens its dock into a strip and the notch follows its lines down", async () => {
  await page.viewport(1100, 700);
  let ask: FieldAsk | undefined;
  const tall = createRawSnippet((given: () => FieldAsk) => ({
    render: () => '<div class="dock" style="block-size: 96px"><input aria-label="Search" /></div>',
    setup: () => {
      ask = given();
    },
  }));
  const screen = await render(Desk, { search: tall, agentRefusal: null, docked: true });
  screen.container.style.blockSize = "600px";
  const tab = () => screen.container.querySelector<HTMLElement>(".tab")!.style.clipPath;
  const switcher = () => screen.container.querySelector<HTMLElement>(".switch")!;
  await expect.poll(() => switcher().style.insetBlockStart).toBe("96px");
  await expect.poll(tab).toContain("96");
  const rest = tab();

  ask!.open(true);
  await expect.poll(() => switcher().style.blockSize).toBe("40px");
  expect(screen.container.querySelector(".field")?.getAttribute("data-open")).toBe("true");
  expect(tab()).not.toBe(rest);
  ask!.open(false);
  await expect.poll(() => switcher().style.blockSize).toBe("30px");
  await expect.poll(tab).toBe(rest);
});

test("the ground follows the camera the canvas reports, and a still desk draws nothing", async () => {
  const draws = vi.spyOn(CanvasRenderingContext2D.prototype, "clearRect");
  const { stage } = await mountWithStage();
  const ground = () => {
    const element = document.querySelector<HTMLCanvasElement>(".ground canvas")!;
    return element.getContext("2d")!.getImageData(0, 0, element.width, element.height).data;
  };
  const inked = (pixels: Uint8ClampedArray) =>
    pixels.reduce((sum, value, at) => (at % 4 === 3 ? sum + value : sum), 0);
  expect(stage.top).toBeGreaterThan(0);
  expect(stage.foot).toBeGreaterThan(0);

  stage.onwork({ x: 0, y: 0, width: 600, height: 300 });
  stage.onviewport({ x: 40, y: 60, zoom: 1 });
  await frame();
  const before = ground();
  expect(inked(before)).toBeGreaterThan(0);

  // The same camera again, a new object each time as the canvas reports it: nothing is drawn.
  const still = draws.mock.calls.length;
  stage.onviewport({ x: 40, y: 60, zoom: 1 });
  stage.onwork({ x: 0, y: 0, width: 600, height: 300 });
  await frame();
  await frame();
  expect(draws.mock.calls.length).toBe(still);

  // A pan moves the dots with the desk.
  stage.onviewport({ x: 140, y: 20, zoom: 1 });
  await frame();
  expect(draws.mock.calls.length).toBeGreaterThan(still);
  expect(ground()).not.toEqual(before);

  // Dropping the canvas camera puts the dots back on the stationary grid.
  stage.onwork(null);
  await frame();
  expect(inked(ground())).toBeGreaterThan(0);
  expect(ground()).not.toEqual(before);
  draws.mockRestore();
});

test("the day's words and the clearing round the stacks fade as the fresh desk leaves rest", async () => {
  desks.all = [card("here", { front: true, empty: true }), card("a"), card("b")];
  const { screen, stage } = await mountWithStage({ fresh: true });
  const desk = screen.container.querySelector<HTMLElement>(".desk")!;
  const words = desk.querySelector<HTMLElement>(".day-words")!;
  await expect.poll(() => words.querySelector(".measure")).not.toBeNull();
  const rest = Math.round(desk.clientHeight * 0.34 + 156);
  expect(stage.rest).toBe(rest);

  const ground = desk.querySelector<HTMLCanvasElement>(".ground canvas")!;
  const dotsUnderWords = () => {
    const scale = ground.width / desk.clientWidth;
    const pixels = ground
      .getContext("2d")!
      .getImageData(
        Math.round((desk.clientWidth / 2 - 80) * scale),
        Math.round((desk.clientHeight * 0.42 - 32) * scale),
        Math.round(160 * scale),
        Math.round(64 * scale),
      ).data;
    return pixels.some((value, index) => index % 4 === 3 && value > 0);
  };

  const work = { x: 0, y: 120, width: 448, height: 200 };
  const view = { x: desk.clientWidth / 2 - 192, y: rest - work.y, zoom: 1 };
  stage.onwork(work);
  stage.onviewport(view);
  await expect.poll(() => words.style.opacity).toBe("1");
  expect(words.inert).toBe(false);
  await frame();
  expect(dotsUnderWords()).toBe(false);

  stage.onwork({ ...work, y: work.y + 35 });
  await expect.poll(() => words.style.opacity).toBe("0.75");
  stage.onwork(work);
  stage.onviewport({ ...view, y: view.y - 70 });
  await expect.poll(() => words.style.opacity).toBe("0.5");
  expect(words.inert).toBe(false);

  stage.onviewport({ ...view, y: view.y - 71 });
  await expect.poll(() => words.inert).toBe(true);
  await expect.poll(dotsUnderWords).toBe(true);

  stage.onviewport({ ...view, y: view.y - 140 });
  await expect.poll(() => words.style.opacity).toBe("0");

  await screen.rerender({ fresh: false });
  expect(desk.querySelector(".day-words")).toBeNull();
  await screen.rerender({ docked: false });
  const empty = desk.querySelector<HTMLElement>(".day-words")!;
  expect(empty.style.opacity).toBe("1");
  expect(empty.inert).toBe(false);
  desks.all = [];
});

test("the notch is 560 wide, and narrower by 160 on a narrow desk", async () => {
  await page.viewport(1100, 700);
  const screen = await mount(null);
  const field = () => screen.container.querySelector<HTMLElement>(".field")!;
  await expect.poll(() => field().style.width).toBe("560px");
  await page.viewport(600, 700);
  await expect
    .poll(() => field().style.width)
    .toBe(`${screen.container.querySelector<HTMLElement>(".desk")!.clientWidth - 160}px`);
});

test("ArrowDown from the field reaches the first desk to continue, and ArrowUp comes back", async () => {
  await page.viewport(1100, 700);
  desks.all = [card("here", { front: true, empty: true }), card("a"), card("b")];
  let ask: FieldAsk | undefined;
  const field = createRawSnippet((given: () => FieldAsk) => ({
    render: () => '<div class="dock"><input aria-label="Search" /></div>',
    setup: () => {
      ask = given();
    },
  }));
  const screen = await render(Desk, { search: field, agentRefusal: null });
  screen.container.style.blockSize = "600px";
  const input = screen.getByRole("textbox", { name: "Search" });
  await expect.poll(() => document.querySelectorAll(".stack").length).toBe(2);
  await input.click();
  expect(ask!.leave()).toBe(true);
  expect(document.activeElement?.textContent).toContain("Desk a");
  await userEvent.keyboard("{ArrowUp}");
  await expect.element(input).toHaveFocus();
  desks.all = [];
  await screen.rerender({ docked: true });
  expect(ask!.leave()).toBe(false);
});

test.each([
  { motion: "a 140px horizontal pan", dx: 140, zoom: 1 },
  { motion: "a 10 percent zoom", dx: 0, zoom: 1.1 },
])("a fresh desk hides the day's words after $motion", async ({ dx, zoom }) => {
  const { screen, stage } = await mountWithStage({ fresh: true });
  const words = screen.container.querySelector<HTMLElement>(".day-words")!;
  const x = screen.container.querySelector<HTMLElement>(".desk")!.clientWidth / 2 - 192;
  const rest = stage.rest!;
  stage.onwork({ x: 0, y: 0, width: 448, height: 200 });
  stage.onviewport({ x, y: rest, zoom: 1 });
  await expect.poll(() => words.style.opacity).toBe("1");

  stage.onviewport({ x: x + dx, y: rest, zoom });
  await expect.poll(() => words.style.opacity).toBe("0");
  expect(words.inert).toBe(true);
});

test("the ground shows soft pools of same-size dots without a separate radial glow", async () => {
  await page.viewport(1100, 700);
  const arcs = vi.spyOn(CanvasRenderingContext2D.prototype, "arc");
  try {
    const screen = await mount(null);
    const canvas = screen.container.querySelector<HTMLCanvasElement>(".ground canvas")!;
    const context = canvas.getContext("2d");
    const radii = () =>
      arcs.mock.calls.flatMap(([, , radius], index) =>
        arcs.mock.contexts[index] === context ? [radius] : [],
      );
    await expect.poll(() => radii().length).toBeGreaterThan(1);
    expect(new Set(radii()).size).toBe(1);
    expect(getComputedStyle(canvas.parentElement!).backgroundImage).toBe("none");
  } finally {
    arcs.mockRestore();
  }
});

test("hiding and removing the desk releases the ground backing", async () => {
  const screen = await mount(null);
  const canvas = screen.container.querySelector<HTMLCanvasElement>(".ground canvas")!;
  await expect.poll(() => canvas.height).toBeGreaterThan(0);
  screen.container.style.display = "none";
  await expect.poll(() => canvas.width).toBe(0);
  expect(canvas.height).toBe(0);
  screen.container.style.display = "";
  await expect.poll(() => canvas.width).toBeGreaterThan(0);
  await screen.unmount();
  expect([canvas.width, canvas.height]).toEqual([0, 0]);
});
