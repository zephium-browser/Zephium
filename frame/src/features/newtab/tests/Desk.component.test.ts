import "$styles/global.css";
import { createRawSnippet } from "svelte";
import { expect, test } from "vitest";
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
  const screen = await render(Desk, { search, agentRefusal, docked: true });
  screen.container.style.blockSize = "600px";
  return screen;
}

const mode = () => document.querySelector(".field")?.getAttribute("data-mode");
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

test("with an agent to ask, ⌘/ turns the field between Search and Agent and Tab moves on", async () => {
  await page.viewport(1100, 700);
  const screen = await mount(null);
  const input = screen.getByRole("textbox", { name: "Search" });
  await input.click();
  expect(mode()).toBe("search");

  await userEvent.keyboard(flip);
  expect(mode()).toBe("agent");
  await expect.element(input).toHaveFocus();
  await userEvent.keyboard(flip);
  expect(mode()).toBe("search");

  await userEvent.keyboard("{Tab}");
  await expect.element(input).not.toHaveFocus();
  expect(mode()).toBe("search");
});

test("the field is one slab: nothing hangs under the notch, and no switch stands on the desk", async () => {
  await page.viewport(1100, 700);
  const screen = await mount(null);
  expect(screen.container.querySelector(".tab, .switch, [role='radio']")).toBeNull();
  expect(screen.container.querySelector(".field")?.getAttribute("data-agent")).toBe("offered");
});

test("with no agent to ask, the field says so on itself and ⌘/ changes nothing", async () => {
  await page.viewport(1100, 700);
  const screen = await mount("No agent here.");
  const input = screen.getByRole("textbox", { name: "Search" });
  expect(screen.container.querySelector(".field")?.getAttribute("data-agent")).toBe("refused");
  await input.click();
  await userEvent.keyboard(flip);
  expect(mode()).toBe("search");
});

test("refusing an available agent returns the field to Search", async () => {
  let ask: FieldAsk | undefined;
  const field = createRawSnippet((given: () => FieldAsk) => ({
    render: () => '<div class="dock"><input aria-label="Search" /></div>',
    setup: () => {
      ask = given();
    },
  }));
  const screen = await render(Desk, { search: field, agentRefusal: null, docked: true });
  ask!.set("agent");
  await expect.poll(mode).toBe("agent");

  await screen.rerender({ agentRefusal: "No agent here." });
  await expect.poll(mode).toBe("search");
  ask!.set("agent");
  await expect.poll(mode).toBe("search");

  await screen.rerender({ agentRefusal: null });
  expect(mode()).toBe("search");
});

test("the notch follows the field's lines down, and the desk keeps its work clear of it", async () => {
  await page.viewport(1100, 700);
  let stage: DeskStage | undefined;
  const canvas = createRawSnippet((given: () => DeskStage) => ({
    render: () => "<div></div>",
    setup: () => {
      stage = given();
    },
  }));
  const tall = createRawSnippet(() => ({
    render: () => '<div class="dock" style="block-size: 52px"><input aria-label="Search" /></div>',
  }));
  const screen = await render(Desk, { search: tall, canvas, agentRefusal: null, docked: true });
  screen.container.style.blockSize = "600px";
  const sheet = () => screen.container.querySelector<HTMLElement>(".sheet")!.style.clipPath;
  await expect.poll(() => stage?.top).toBe(52 + 12);
  const rest = sheet();

  screen.container.querySelector<HTMLElement>(".dock")!.style.blockSize = "96px";
  await expect.poll(() => stage?.top).toBe(96 + 12);
  expect(sheet()).not.toBe(rest);
  expect(sheet()).toContain("96");
});

test("the ground follows the camera the canvas reports, and a still desk draws nothing", async () => {
  const { screen, stage } = await mountWithStage();
  const ground = screen.container.querySelector<SVGSVGElement>(".ground svg")!;
  const pan = ground.transform.baseVal.getItem(0);
  stage.onviewport({ x: 40, y: 60, zoom: 1 });
  await frame();
  expect([pan.matrix.e, pan.matrix.f]).toEqual([-14, -12]);
  stage.onviewport({ x: 140, y: 20, zoom: 1 });
  await frame();
  expect(ground.transform.baseVal.getItem(0)).toBe(pan);
  expect([pan.matrix.e, pan.matrix.f]).toEqual([-4, -16]);
  expect(screen.container.querySelector(".ground canvas")).toBeNull();
});

test("the day's line fades as the fresh desk leaves rest", async () => {
  const { screen, stage } = await mountWithStage({ fresh: true });
  const desk = screen.container.querySelector<HTMLElement>(".desk")!;
  const words = desk.querySelector<HTMLElement>(".day-words")!;
  await expect.poll(() => words.querySelector(".line")).not.toBeNull();
  const rest = Math.round(desk.clientHeight * 0.34 + 156);
  expect(stage.rest).toBe(rest);

  const work = { x: 0, y: 120, width: 448, height: 200 };
  const view = { x: desk.clientWidth / 2 - 192, y: rest - work.y, zoom: 1 };
  stage.onwork(work);
  stage.onviewport(view);
  await expect.poll(() => words.style.opacity).toBe("1");
  expect(words.inert).toBe(false);

  stage.onwork({ ...work, y: work.y + 35 });
  await expect.poll(() => words.style.opacity).toBe("0.75");
  stage.onwork(work);
  stage.onviewport({ ...view, y: view.y - 70 });
  await expect.poll(() => words.style.opacity).toBe("0.5");
  expect(words.inert).toBe(false);

  stage.onviewport({ ...view, y: view.y - 71 });
  await expect.poll(() => words.inert).toBe(true);

  stage.onviewport({ ...view, y: view.y - 140 });
  await expect.poll(() => words.style.opacity).toBe("0");

  await screen.rerender({ fresh: false });
  expect(desk.querySelector(".day-words")).toBeNull();
  // An empty desk is the new tab, not the day's words; it recedes once work stands on it.
  await screen.rerender({ docked: false });
  expect(desk.querySelector(".day-words")).toBeNull();
  await expect.poll(() => desk.querySelector(".rest time")).not.toBeNull();
  await screen.rerender({ docked: true });
  await expect.poll(() => desk.querySelector(".rest")).toBeNull();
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

test("ArrowDown from the field stays in the field: an empty desk holds nothing to walk to", async () => {
  let ask: FieldAsk | undefined;
  const field = createRawSnippet((given: () => FieldAsk) => ({
    render: () => '<div class="dock"><input aria-label="Search" /></div>',
    setup: () => {
      ask = given();
    },
  }));
  await render(Desk, { search: field, agentRefusal: null });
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
  const screen = await mount(null);
  const ground = screen.container.querySelector<HTMLElement>(".ground")!;
  expect(ground.querySelectorAll("pattern use")).toHaveLength(4);
  expect(ground.querySelectorAll("circle")).toHaveLength(1);
  expect(getComputedStyle(ground).backgroundImage).toBe("none");
});
