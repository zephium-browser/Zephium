import "$styles/global.css";
import { createRawSnippet } from "svelte";
import { expect, test, vi } from "vitest";
import { render } from "vitest-browser-svelte";
import { page, userEvent } from "vitest/browser";
import Desk from "../components/Desk.svelte";
import type { DeskStage } from "../lib/desk";

const search = createRawSnippet(() => ({
  render: () => '<div class="dock"><input aria-label="Search" /></div>',
}));

async function mount(agentRefusal: string | null) {
  const screen = await render(Desk, { search, agentRefusal, docked: true });
  screen.container.style.blockSize = "600px";
  return screen;
}

const asking = () =>
  document.querySelector('button[aria-label="Ask the agent"]')?.getAttribute("aria-pressed");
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

test("with an agent to ask, Tab in the field switches what it asks and Shift+Tab leaves", async () => {
  await page.viewport(1100, 700);
  const screen = await mount(null);
  const input = screen.getByRole("textbox", { name: "Search" });
  await input.click();
  await expect
    .element(screen.getByRole("button", { name: "Ask the agent" }))
    .toHaveAttribute("aria-pressed", "false");

  await userEvent.keyboard("{Tab}");
  expect(asking()).toBe("true");
  expect(screen.container.querySelector(".field")?.getAttribute("data-mode")).toBe("agent");
  await expect.element(input).toHaveFocus();
  await userEvent.keyboard("{Tab}");
  expect(asking()).toBe("false");

  await userEvent.keyboard("{Shift>}{Tab}{/Shift}");
  await expect.element(input).not.toHaveFocus();
  expect(asking()).toBe("false");
});

test("with no agent to ask, Tab moves on from the field like anywhere else", async () => {
  await page.viewport(1100, 700);
  const screen = await mount("No agent here.");
  const input = screen.getByRole("textbox", { name: "Search" });
  await expect
    .element(screen.getByRole("button", { name: "Ask the agent" }))
    .not.toBeInTheDocument();
  await input.click();
  await userEvent.keyboard("{Tab}");
  await expect.element(input).not.toHaveFocus();
  expect(asking()).toBeUndefined();
});

test("refusing an available agent removes its control and returns the field to Search", async () => {
  const screen = await mount(null);
  const toggle = screen.getByRole("button", { name: "Ask the agent" });
  await toggle.click();
  expect(asking()).toBe("true");

  await screen.rerender({ agentRefusal: "No agent here." });
  await expect.element(toggle).not.toBeInTheDocument();
  expect(screen.container.querySelector(".field")?.getAttribute("data-mode")).toBe("search");

  await screen.rerender({ agentRefusal: null });
  await expect.element(toggle).toHaveAttribute("aria-pressed", "false");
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

test("the day's words and their clearing fade as the fresh desk leaves rest", async () => {
  const { screen, stage } = await mountWithStage({ fresh: true });
  const desk = screen.container.querySelector<HTMLElement>(".desk")!;
  const words = desk.querySelector<HTMLElement>(".day-words")!;
  expect(words.querySelector(".day")).not.toBeNull();
  const rest = Math.round(desk.clientHeight * 0.34 + 156);
  expect(stage.rest).toBe(rest);

  const ground = desk.querySelector<HTMLCanvasElement>(".ground canvas")!;
  const dotsUnderWords = () => {
    const scale = ground.width / desk.clientWidth;
    const pixels = ground
      .getContext("2d")!
      .getImageData(
        Math.round((desk.clientWidth / 2 - 80) * scale),
        Math.round((rest - 132) * scale),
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
