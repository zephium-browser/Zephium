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

const checked = () => document.querySelector('[role="radio"][aria-checked="true"]')?.textContent;

test("with an agent to ask, Tab in the field switches what it asks and Shift+Tab leaves", async () => {
  await page.viewport(1100, 700);
  const screen = await mount(null);
  const input = screen.getByRole("textbox", { name: "Search" });
  await input.click();
  expect(checked()).toBe("Search");

  await userEvent.keyboard("{Tab}");
  expect(checked()).toBe("Agent");
  await expect.element(input).toHaveFocus();
  await userEvent.keyboard("{Tab}");
  expect(checked()).toBe("Search");

  await userEvent.keyboard("{Shift>}{Tab}{/Shift}");
  await expect.element(input).not.toHaveFocus();
  expect(checked()).toBe("Search");
});

test("with no agent to ask, Tab moves on from the field like anywhere else", async () => {
  await page.viewport(1100, 700);
  const screen = await mount("No agent here.");
  const input = screen.getByRole("textbox", { name: "Search" });
  await expect
    .element(screen.getByRole("radiogroup", { name: "What to ask" }))
    .not.toBeInTheDocument();
  await input.click();
  await userEvent.keyboard("{Tab}");
  await expect.element(input).not.toHaveFocus();
  expect(checked()).toBeUndefined();
});

test("refusing an available agent removes the switch and returns the field to Search", async () => {
  const screen = await mount(null);
  const group = screen.getByRole("radiogroup", { name: "What to ask" });
  await group.getByRole("radio", { name: "Agent" }).click();
  expect(checked()).toBe("Agent");

  await screen.rerender({ agentRefusal: "No agent here." });
  await expect.element(group).not.toBeInTheDocument();
  expect(screen.container.querySelector(".field")?.getAttribute("data-mode")).toBe("search");

  await screen.rerender({ agentRefusal: null });
  await expect
    .element(group.getByRole("radio", { name: "Search" }))
    .toHaveAttribute("aria-checked", "true");
});

test("the ground follows the camera the canvas reports, and a still desk draws nothing", async () => {
  await page.viewport(1100, 700);
  let stage: DeskStage | undefined;
  const canvas = createRawSnippet((given: () => DeskStage) => ({
    render: () => "<div></div>",
    setup: () => {
      stage = given();
    },
  }));
  const draws = vi.spyOn(CanvasRenderingContext2D.prototype, "clearRect");
  const screen = await render(Desk, { search, canvas, docked: true, agentRefusal: null });
  screen.container.style.blockSize = "600px";
  const frame = () => new Promise((done) => requestAnimationFrame(() => setTimeout(done, 0)));
  const ground = () => {
    const element = document.querySelector<HTMLCanvasElement>(".ground canvas")!;
    return element.getContext("2d")!.getImageData(0, 0, element.width, element.height).data;
  };
  const inked = (pixels: Uint8ClampedArray) =>
    pixels.reduce((sum, value, at) => (at % 4 === 3 ? sum + value : sum), 0);
  await expect.poll(() => stage).toBeDefined();
  expect(stage!.top).toBeGreaterThan(0);
  expect(stage!.foot).toBeGreaterThan(0);

  stage!.onwork({ x: 0, y: 0, width: 600, height: 300 });
  stage!.onviewport({ x: 40, y: 60, zoom: 1 });
  await frame();
  const before = ground();
  expect(inked(before)).toBeGreaterThan(0);

  // The same camera again, a new object each time as the canvas reports it: nothing is drawn.
  const still = draws.mock.calls.length;
  stage!.onviewport({ x: 40, y: 60, zoom: 1 });
  stage!.onwork({ x: 0, y: 0, width: 600, height: 300 });
  await frame();
  await frame();
  expect(draws.mock.calls.length).toBe(still);

  // A pan moves the dots with the desk.
  stage!.onviewport({ x: 140, y: 20, zoom: 1 });
  await frame();
  expect(draws.mock.calls.length).toBeGreaterThan(still);
  expect(ground()).not.toEqual(before);

  // Dropping the canvas camera puts the dots back on the stationary grid.
  stage!.onwork(null);
  await frame();
  expect(inked(ground())).toBeGreaterThan(0);
  expect(ground()).not.toEqual(before);
  draws.mockRestore();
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
