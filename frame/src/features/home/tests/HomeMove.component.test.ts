import { afterEach, expect, test, vi } from "vitest";
import { page } from "vitest/browser";
import { cleanup, render } from "vitest-browser-svelte";
import { SvelteMap } from "svelte/reactivity";
import "$styles/global.css";
import {
  desks,
  deskThingKey,
  type DeskMove,
  type DeskPlacement,
  type DeskThing,
} from "$domain/desks";
import type { Viewport } from "$shared/canvas";
import { homeDesk } from "$features/home";
import CanvasStage from "./CanvasStage.svelte";
import * as fixture from "./fixtures";

vi.mock("$shared/ipc/bindings", async () => {
  const { mockBindings } = await import("$shared/testing/bindings");
  return mockBindings({ workReleaseMemory: async () => true });
});

afterEach(() => {
  cleanup();
  desks.connectPlacement(null);
  homeDesk.setMode("move");
  document.documentElement.dataset.theme = "dark";
});

const query = "s:q-stripe";
const child = "r:q-stripe";
const model = () => fixture.home([fixture.large(), fixture.raycast()]);
const at = (id: string) =>
  document.querySelector<HTMLElement>(`[data-canvas-stop="${CSS.escape(id)}"]`)!;
const flow = (id: string) =>
  document.querySelector<HTMLElement>(`.svelte-flow__node[data-id="${CSS.escape(id)}"]`)!;
const pane = () => document.querySelector(".svelte-flow__pane")!;
const selected = () =>
  [...document.querySelectorAll<HTMLElement>(".desk-picked")].map((node) => node.dataset.id);
const centre = (node: HTMLElement) => {
  const { x, y, width, height } = node.getBoundingClientRect();
  return { x: x + width / 2, y: y + height / 2 };
};

function pointer(target: Element, type: string, x: number, y: number) {
  target.dispatchEvent(
    new PointerEvent(type, {
      pointerId: 7,
      pointerType: "mouse",
      isPrimary: true,
      button: 0,
      buttons: type === "pointerup" ? 0 : 1,
      clientX: x,
      clientY: y,
      bubbles: true,
      cancelable: true,
    }),
  );
}
function grab(target: HTMLElement) {
  const { x, y } = centre(target);
  pointer(target, "pointerdown", x, y);
  return {
    move: (dx: number, dy: number) => pointer(target, "pointermove", x + dx, y + dy),
    drop: (dx: number, dy: number) => pointer(target, "pointerup", x + dx, y + dy),
  };
}

async function stage(home = model(), width = 1440, height = 900, refusal = false) {
  const saved = new SvelteMap<string, DeskPlacement>();
  const place = vi.fn(async (changes: DeskMove[]) => {
    if (refusal) return { ok: false, refusal: "changed" } as const;
    for (const { thing, x, y } of changes) saved.set(deskThingKey(thing), { x, y });
    return { ok: true } as const;
  });
  const tidy = vi.fn(async (things: DeskThing[]) => {
    for (const thing of things) saved.delete(deskThingKey(thing));
    return { ok: true } as const;
  });
  desks.connectPlacement(() => ({
    place,
    tidy,
    placement: (thing) => saved.get(deskThingKey(thing)),
    things: () => [],
    add: async () => ({ ok: true }) as const,
    remove: async () => ({ ok: true }) as const,
  }));
  const placements = desks.placements("move-test");
  let view: Viewport = { x: 0, y: 0, zoom: 1 };
  await page.viewport(width, height);
  const screen = await render(CanvasStage, {
    home,
    placements,
    onviewport: (next) => (view = next),
  });
  await expect.poll(() => at(query), { timeout: 10_000 }).toBeTruthy();
  return { screen, place, tidy, placements, view: () => view };
}

test("a drop sends one canvas position and preserves the camera and its child", async () => {
  const { place, view } = await stage();
  const before = flow(query).getBoundingClientRect();
  const branch = flow(child);
  const childBefore = branch.getBoundingClientRect();
  const camera = { ...view() };
  const drag = grab(at(query));
  drag.move(40, 16);
  drag.move(80, 40);
  await expect.poll(() => flow(query).getBoundingClientRect().x).toBeCloseTo(before.x + 80, 0);
  expect(branch.getBoundingClientRect().x).toBeCloseTo(childBefore.x + 80, 0);
  drag.drop(80, 40);
  await expect.poll(() => place.mock.calls.length).toBe(1);
  expect(place).toHaveBeenCalledWith([
    {
      thing: { search: "q-stripe" },
      x: Math.round((before.x + 80 - camera.x) / camera.zoom),
      y: Math.round((before.y + 40 - camera.y) / camera.zoom),
    },
  ]);
  expect(view()).toEqual(camera);
  expect(flow(child)).toBe(branch);
});

test("a link inside the head keeps its click and never starts a move", async () => {
  const { place } = await stage();
  const link = document.createElement("a");
  link.href = "#kept-page";
  link.textContent = "Kept page";
  const opened = vi.fn((event: Event) => event.preventDefault());
  link.addEventListener("click", opened);
  at(query).append(link);
  const drag = grab(link);
  drag.move(80, 0);
  drag.drop(80, 0);
  link.click();
  expect(opened).toHaveBeenCalledTimes(1);
  expect(place).not.toHaveBeenCalled();
});

test("a projection arriving during a drag leaves the group alone until drop", async () => {
  const { screen, place } = await stage(fixture.home([fixture.large()]));
  const newPage = "o:q-stripe/1";
  expect(at(newPage)).toBeNull();
  const head = flow(query);
  const branch = flow(child);
  const drag = grab(at(query));
  const original = head.getBoundingClientRect();
  drag.move(80, 0);
  await expect.poll(() => head.getBoundingClientRect().x).toBeCloseTo(original.x + 80, 0);
  const before = head.getBoundingClientRect();
  const childBefore = branch.getBoundingClientRect();
  await screen.rerender({ home: fixture.openedPages() });
  expect(flow(query)).toBe(head);
  expect(flow(child)).toBe(branch);
  expect(head.getBoundingClientRect()).toEqual(before);
  expect(branch.getBoundingClientRect()).toEqual(childBefore);
  expect(at(newPage)).toBeNull();
  drag.drop(80, 0);
  await expect.poll(() => place.mock.calls.length).toBe(1);
  await expect.poll(() => at(newPage)).toBeTruthy();
});

test("marquee and Shift-click select only things and Escape clears that selection", async () => {
  await stage();
  homeDesk.setMode("select");
  const a = centre(at(query));
  const b = centre(at(child));
  pointer(pane(), "pointerdown", Math.min(a.x, b.x) - 4, Math.min(a.y, b.y) - 4);
  pointer(pane(), "pointermove", Math.max(a.x, b.x) + 4, Math.max(a.y, b.y) + 4);
  await expect.poll(() => document.querySelector(".marquee")).toBeTruthy();
  pointer(pane(), "pointerup", Math.max(a.x, b.x) + 4, Math.max(a.y, b.y) + 4);
  await expect.poll(selected).toEqual([query]);

  const shiftClick = () =>
    at("s:q-raycast").dispatchEvent(new MouseEvent("click", { bubbles: true, shiftKey: true }));
  shiftClick();
  await expect.poll(selected).toEqual([query, "s:q-raycast"]);
  shiftClick();
  await expect.poll(selected).toEqual([query]);
  document.body.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", bubbles: true }));
  await expect.poll(selected).toEqual([]);
});

test("dragging one selected head moves the whole selection in a single write", async () => {
  const { place, view } = await stage();
  homeDesk.setMode("select");
  const neighbour = "s:q-raycast";
  const a = flow(query).getBoundingClientRect();
  const b = flow(neighbour).getBoundingClientRect();
  const start = { x: Math.min(a.x, b.x) - 8, y: Math.min(a.y, b.y) - 8 };
  const end = { x: Math.max(a.x, b.x) + 16, y: Math.max(a.y, b.y) + 16 };
  pointer(pane(), "pointerdown", start.x, start.y);
  pointer(pane(), "pointermove", end.x, end.y);
  pointer(pane(), "pointerup", end.x, end.y);
  await expect.poll(selected).toEqual([query, neighbour]);
  const zoom = view().zoom;
  const drag = grab(at(query));
  drag.move(64, 24);
  await expect.poll(() => flow(neighbour).getBoundingClientRect().x).toBeCloseTo(b.x + 64, 0);
  drag.drop(64, 24);
  await expect.poll(() => place.mock.calls.length).toBe(1);
  const [one, two] = place.mock.calls[0]![0];
  expect(one?.thing).toEqual({ search: "q-stripe" });
  expect(two?.thing).toEqual({ search: "q-raycast" });
  expect((two?.x ?? 0) - (one?.x ?? 0)).toBeCloseTo((b.x - a.x) / zoom, 0);
  expect((two?.y ?? 0) - (one?.y ?? 0)).toBeCloseTo((b.y - a.y) / zoom, 0);
});

test("a refused drop returns to the model position", async () => {
  const { place, placements } = await stage(model(), 1440, 900, true);
  const before = flow(query).getBoundingClientRect();
  const drag = grab(at(query));
  drag.move(120, 64);
  await expect.poll(() => flow(query).getBoundingClientRect().x).toBeCloseTo(before.x + 120, 0);
  drag.drop(120, 64);
  await expect.poll(() => placements.failure).toBe("changed");
  expect(place).toHaveBeenCalledTimes(1);
  await expect.poll(() => flow(query).getBoundingClientRect().x).toBeCloseTo(before.x, 0);
  expect(flow(query).getBoundingClientRect().y).toBeCloseTo(before.y, 0);
});

test("Alt arrows persist an integer move, and Tidy returns the selected thing", async () => {
  const { place, tidy } = await stage();
  const head = at(query);
  head.focus();
  head.dispatchEvent(
    new KeyboardEvent("keydown", { key: "ArrowRight", bubbles: true, altKey: true }),
  );
  head.dispatchEvent(
    new KeyboardEvent("keydown", { key: "ArrowDown", bubbles: true, altKey: true, shiftKey: true }),
  );
  await expect.poll(() => place.mock.calls.length).toBe(2);
  const [first, last] = place.mock.calls.map(([batch]) => batch[0]!);
  expect(first?.x).toBe(24);
  expect(last?.y).toBe((first?.y ?? 0) + 96);
  homeDesk.setMode("select");
  head.click();
  homeDesk.tidy("selection");
  await expect.poll(() => tidy.mock.calls.length).toBe(1);
  expect(tidy).toHaveBeenCalledExactlyOnceWith([{ search: "q-stripe" }]);
});

for (const theme of ["light", "dark"]) {
  for (const [width, height] of [
    [1440, 900],
    [900, 640],
  ] as const) {
    test(`Placed desk, ${theme}, ${width}×${height}`, async () => {
      document.documentElement.dataset.theme = theme;
      document.documentElement.dataset.material = "none";
      const { place } = await stage(model(), width, height);
      const drag = grab(at(query));
      drag.move(72, 48);
      drag.drop(72, 48);
      await expect.poll(() => place.mock.calls.length).toBe(1);
      homeDesk.setMode("select");
      at(query).click();
      await expect.poll(selected).toEqual([query]);
      await page.screenshot({
        path: `../../../../../target/desk-move/placed-${theme}-${width}.png`,
      });
    });
  }
}
