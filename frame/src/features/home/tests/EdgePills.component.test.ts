import { afterEach, expect, test, vi } from "vitest";
import { page } from "vitest/browser";
import { cleanup, render } from "vitest-browser-svelte";
import "$styles/global.css";
import type { CanvasSearchGroup, Rect } from "$shared/canvas";
import EdgePills from "../components/EdgePills.svelte";
import { PILL } from "../lib/edges";

vi.mock("$shared/ipc/bindings", async () => {
  const { mockBindings } = await import("$shared/testing/bindings");
  return mockBindings({});
});

afterEach(() => cleanup());

const group = (id: string, box: Rect): CanvasSearchGroup => ({
  id,
  label: id,
  box,
  head: box,
  stops: [`s:${id}`],
  draggable: false,
  draw: (() => {}) as unknown as CanvasSearchGroup["draw"],
  place: async () => false,
  tidy: async () => false,
});
const apart = (a: DOMRect, b: Rect) =>
  a.right <= b.x || a.left >= b.x + b.width || a.bottom <= b.y || a.top >= b.y + b.height;

test("an edge pill stands clear of the desk's cards and of a map's results handle, and steps aside while the camera moves", async () => {
  await page.viewport(1000, 800);
  const host = document.createElement("div");
  host.style.cssText = "position:fixed;inset:0";
  document.body.append(host);
  const middle = (100 + 800 - 80 - PILL.height) / 2;
  // A card of the desk's own across the left gutter's middle, and a map whose handle
  // hangs into that gutter below it: the pill must find room past both.
  const card = { x: 0, y: middle - 60, width: 260, height: 120 };
  const map = group("q-map", { x: 0, y: middle + 60, width: 360, height: 400 });
  map.map = { born: true, content: { x: 0, y: middle + 70, width: 300, height: 110 } };
  const props = {
    groups: [group("q-far", { x: -3000, y: 300, width: 300, height: 120 }), map],
    avoid: [card] as Rect[],
    camera: { x: 0, y: 0, zoom: 1 },
    moving: false,
    top: 100,
    bottom: 80,
    onreveal: () => {},
  };
  const screen = await render(EdgePills, { target: host, props });
  const pill = () => host.querySelector<HTMLElement>('.pill[data-side="left"]');
  await expect.poll(pill).not.toBeNull();
  const box = pill()!.getBoundingClientRect();
  expect(apart(box, card), "over the desk's card").toBe(true);
  expect(apart(box, map.map.content!), "over the map's results handle").toBe(true);

  await screen.rerender({ ...props, moving: true });
  await expect.poll(() => getComputedStyle(pill()!).opacity).toBe("0");
  expect(getComputedStyle(pill()!).pointerEvents).toBe("none");
  await screen.rerender({ ...props, camera: { x: 0, y: -200, zoom: 1 } });
  await expect.poll(() => getComputedStyle(pill()!).opacity).toBe("1");
  host.remove();
});
