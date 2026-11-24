import { afterEach, expect, test, vi } from "vitest";
import { commands, page } from "vitest/browser";
import { cleanup, render } from "vitest-browser-svelte";
import "$styles/global.css";
import type { HomeModel } from "$domain/home";
import { layout } from "../lib/layout";
import CanvasStage from "./CanvasStage.svelte";
import * as fixture from "./fixtures";
import { iconImage, pictured } from "./pictures";

vi.mock("$shared/ipc/bindings", async () => {
  const { mockBindings } = await import("$shared/testing/bindings");
  return mockBindings({ workReleaseMemory: async () => true });
});

const shots = "../../../../../target/desk-tree";
afterEach(() => {
  cleanup();
  document.documentElement.dataset.theme = "dark";
});

const WIDE = [1440, 900] as const;
const NARROW = [1100, 700] as const;

const RESTORED: Record<string, "unsaved" | "failed"> = {
  "q-stripe": "unsaved",
  "q-grinders": "unsaved",
  "q-figma": "failed",
};

const SCENES: Record<
  string,
  { home: () => HomeModel; narrow?: boolean; far?: boolean; saved?: typeof RESTORED }
> = {
  search: { home: () => fixture.home([fixture.large()]), narrow: true },
  compare: { home: () => fixture.home([fixture.compare(0)]), narrow: true },
  opened: { home: fixture.openedPages },
  menu: { home: () => fixture.home([fixture.stripe()]) },
  reading: { home: fixture.states },
  failure: { home: fixture.quietFailures },
  desk: { home: fixture.fullDesk },
  far: { home: fixture.fullDesk, far: true },
  day: { home: fixture.busy },
  restored: { home: fixture.fullDesk, saved: RESTORED },
  "restored-far": { home: fixture.fullDesk, far: true, saved: RESTORED },
};

async function stage(
  home: HomeModel,
  theme: string,
  width: number,
  height: number,
  saved?: typeof RESTORED,
) {
  await page.viewport(width, height);
  document.documentElement.dataset.theme = theme;
  document.documentElement.dataset.material = "none";
  const screen = await render(CanvasStage, {
    home,
    icon: iconImage,
    saved: (search: string) => saved?.[search] ?? null,
  });
  await expect
    .poll(() => screen.container.querySelectorAll(".svelte-flow__node").length, {
      timeout: 10_000,
    })
    .toBeGreaterThan(2);
  await new Promise((done) => setTimeout(done, 700));
  return screen;
}

/** Steps the view back as a pinch would, about the middle of the window. */
async function stepBack(root: HTMLElement, steps: number) {
  const pane = root.querySelector(".svelte-flow__pane")!;
  for (let step = 0; step < steps; step++) {
    pane.dispatchEvent(
      new WheelEvent("wheel", {
        deltaY: 40,
        ctrlKey: true,
        clientX: 500,
        clientY: 400,
        bubbles: true,
        cancelable: true,
      }),
    );
    await new Promise((done) => setTimeout(done, 30));
  }
  await new Promise((done) => setTimeout(done, 700));
}

for (const [scene, { home, narrow, far, saved }] of Object.entries(SCENES))
  for (const look of ["bare", "pictures"] as const)
    for (const theme of ["light", "dark"])
      for (const [width, height] of narrow ? [WIDE, NARROW] : [WIDE])
        test(`Desk ${scene}, ${look}, ${theme}, ${width}×${height}`, async () => {
          const model = look === "pictures" ? pictured(home()) : pictured(home(), false);
          const screen = await stage(model, theme, width, height, saved);
          if (far) await stepBack(screen.container, 14);
          await page.screenshot({ path: `${shots}/${scene}-${look}-${theme}-${width}.png` });
        });

const at = (root: HTMLElement, id: string) =>
  root.querySelector<HTMLElement>(`[data-canvas-stop="${CSS.escape(id)}"]`);

for (const theme of ["light", "dark"]) {
  test(`Desk with a section's held links on hover and two things selected, ${theme}`, async () => {
    const screen = await stage(pictured(fixture.home([fixture.large()])), theme, 1440, 900);
    at(screen.container, "p:q-stripe/0/pricing")!.click();
    at(screen.container, "a:q-stripe/2")!.dispatchEvent(
      new MouseEvent("click", { bubbles: true, shiftKey: true, detail: 1 }),
    );
    at(screen.container, "p:q-stripe/0/payments")!.dispatchEvent(new PointerEvent("pointerenter"));
    await expect.poll(() => document.querySelector(".hover")).not.toBeNull();
    await new Promise((done) => setTimeout(done, 300));
    await page.screenshot({ path: `${shots}/hover-${theme}-1440.png` });
  });

  test(`Desk with every main section's menu shown, ${theme}`, async () => {
    const screen = await stage(pictured(fixture.home([fixture.stripe()])), theme, 1440, 900);
    for (const row of ["products", "developers"])
      at(screen.container, `p:q-payments/0/${row}`)!.dispatchEvent(
        new MouseEvent("dblclick", { bubbles: true }),
      );
    at(screen.container, "p:q-payments/0/more")?.click();
    await new Promise((done) => setTimeout(done, 700));
    await page.screenshot({ path: `${shots}/menus-${theme}-1440.png` });
  });
}

const frame = () => new Promise<number>((done) => requestAnimationFrame(done));
const spread = (values: number[]) => {
  const sorted = [...values].sort((a, b) => a - b);
  const at = (share: number) =>
    Math.round(sorted[Math.floor((sorted.length - 1) * share)]! * 10) / 10;
  return { median: at(0.5), p90: at(0.9), max: at(1) };
};

test("A full desk: how much is laid out, how much is drawn, and how fast it pans", async () => {
  const model = pictured(fixture.fullDesk());
  const searches = model.today.entries.map((entry) => entry.id);
  const view = {
    expanded: new Set<string>(),
    shown: new Set<string>(),
    open: searches,
    lead: searches[0]!,
    marked: null,
  };
  const laying: number[] = [];
  let laid = layout([model.today, ...model.earlier], model.today.key, view);
  for (let run = 0; run < 30; run++) {
    const started = performance.now();
    laid = layout([model.today, ...model.earlier], model.today.key, view);
    laying.push(performance.now() - started);
  }
  await page.viewport(1440, 900);
  document.documentElement.dataset.theme = "dark";
  const started = performance.now();
  const screen = await render(CanvasStage, { home: model, icon: iconImage });
  await expect
    .poll(() => screen.container.querySelectorAll(".svelte-flow__node").length, { timeout: 10_000 })
    .toBeGreaterThan(2);
  await frame();
  const firstDraw = performance.now() - started;
  await new Promise((done) => setTimeout(done, 700));
  const drawnAtRest = screen.container.querySelectorAll(".svelte-flow__node").length;
  const pane = screen.container.querySelector(".svelte-flow__pane")!;
  const pan = async (deltaY: number, ctrlKey = false) => {
    const frames: number[] = [];
    let last = await frame();
    for (let step = 0; step < 60; step++) {
      pane.dispatchEvent(
        new WheelEvent("wheel", {
          deltaY,
          ctrlKey,
          clientX: 700,
          clientY: 450,
          bubbles: true,
          cancelable: true,
        }),
      );
      const now = await frame();
      frames.push(now - last);
      last = now;
    }
    return spread(frames);
  };
  const panning = await pan(-60);
  const zooming = await pan(12, true);
  await new Promise((done) => setTimeout(done, 700));
  const drawnFar = screen.container.querySelectorAll(".svelte-flow__node").length;
  const numbers = {
    searches: searches.length,
    nodes: laid.nodes.filter((node) => node.kind !== "lines").length,
    stops: laid.stops.length,
    lines: laid.parents.size,
    layoutMs: spread(laying),
    firstDrawMs: Math.round(firstDraw),
    drawnAtRest,
    drawnFar,
    panFrameMs: panning,
    zoomFrameMs: zooming,
  };
  await commands.writeFile("../target/desk-tree/perf.json", JSON.stringify(numbers, null, 1));
  expect(drawnAtRest).toBeLessThan(laid.nodes.length);
});
