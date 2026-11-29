import "$styles/global.css";
import { createRawSnippet } from "svelte";
import { expect, test, vi } from "vitest";
import { render } from "vitest-browser-svelte";
import { page, userEvent } from "vitest/browser";
import { IS_MAC } from "$shared/platform";
import Desk from "../components/Desk.svelte";
import type { DeskStage } from "../lib/desk";
import type { FieldAsk } from "../lib/field";

const search = createRawSnippet(() => ({
  render: () => '<div class="dock"><input aria-label="Search" /></div>',
}));

async function mount(agentRefusal: string | null) {
  const screen = await render(Desk, { search, agentRefusal, showingToday: false });
  screen.container.style.blockSize = "600px";
  return screen;
}

const asking = () =>
  document.querySelector('[role="radio"][aria-checked="true"]')?.textContent?.trim();
const flip = IS_MAC ? "{Meta>}/{/Meta}" : "{Control>}/{/Control}";
const frame = () => new Promise((done) => requestAnimationFrame(() => setTimeout(done, 0)));

async function mountWithStage() {
  await page.viewport(1100, 700);
  let stage: DeskStage | undefined;
  const canvas = createRawSnippet((given: () => DeskStage) => ({
    render: () => '<div class="work-canvas"><button>Stage stop</button></div>',
    setup: () => {
      stage = given();
    },
  }));
  const screen = await render(Desk, { search, canvas, showingToday: false, agentRefusal: null });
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

test("with no agent to ask, there is no dock and ⌘/ changes nothing", async () => {
  await page.viewport(1100, 700);
  const screen = await mount("No agent here.");
  const input = screen.getByRole("textbox", { name: "Search" });
  await expect.element(screen.getByRole("radiogroup")).not.toBeInTheDocument();
  expect(screen.container.querySelector(".tab")).toBeNull();
  await input.click();
  await userEvent.keyboard(flip);
  expect(screen.container.querySelector(".field")?.getAttribute("data-mode")).toBe("search");
});

test("refusing an available agent removes the dock and returns the field to Search", async () => {
  const screen = await mount(null);
  await screen.getByRole("radio", { name: "Agent" }).click();
  expect(asking()).toBe("Agent");

  await screen.rerender({ agentRefusal: "No agent here." });
  await expect.element(screen.getByRole("radiogroup")).not.toBeInTheDocument();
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
  const screen = await render(Desk, { search: tall, agentRefusal: null, showingToday: false });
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

test("Today keeps the canvas mounted and makes its controls inert", async () => {
  const { screen, stage } = await mountWithStage();
  stage.onwork({ x: 0, y: 0, width: 340, height: 200 });
  const canvas = screen.container.querySelector<HTMLElement>(".work-canvas")!;
  expect(canvas.inert).toBe(false);
  await screen.rerender({ showingToday: true });
  expect(screen.container.querySelector(".work-canvas")).toBe(canvas);
  expect(canvas.inert).toBe(true);
  await screen.rerender({ showingToday: false });
  expect(canvas.inert).toBe(false);
});

test("the outgoing task stays on stage until its fold finishes and is inert throughout", async () => {
  const canvas = createRawSnippet((given: () => DeskStage) => ({
    render: () => '<div class="canvas-card" inert><div class="work-canvas"></div></div>',
    setup: () => given().onwork({ x: 0, y: 0, width: 340, height: 200 }),
  }));
  const screen = await render(Desk, { search, canvas, showingToday: true });
  const card = screen.container.querySelector<HTMLElement>(".canvas-card")!;
  const stage = card.querySelector<HTMLElement>(".work-canvas")!;
  expect(stage.inert).toBe(true);
  expect(getComputedStyle(stage).visibility).toBe("visible");
  card.inert = false;
  expect(getComputedStyle(stage).visibility).toBe("hidden");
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
