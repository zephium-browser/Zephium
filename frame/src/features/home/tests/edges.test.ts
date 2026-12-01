import { expect, it } from "vitest";
import { onScreen, outside, PILL, pillSpot } from "../lib/edges";

const room = { width: 1000, height: 800, top: 100, bottom: 80 };
const box = (x: number, y: number) => ({ x, y, width: 200, height: 100 });

it("counts what stands wholly past each edge and names the nearest to go to", () => {
  const sides = outside(
    [
      { id: "far-left", box: box(-2000, 300) },
      { id: "left", box: box(-600, 300) },
      { id: "in", box: box(300, 300) },
      { id: "half-out", box: box(900, 300) },
      { id: "above", box: box(400, -400) },
      { id: "below", box: box(400, 900) },
    ],
    { x: 0, y: 0, zoom: 1 },
    room,
  );
  expect(Object.fromEntries(sides)).toEqual({
    left: { count: 2, nearest: "left" },
    top: { count: 1, nearest: "above" },
    bottom: { count: 1, nearest: "below" },
  });
});

it("reads the room through the camera's pan and zoom, under the chrome", () => {
  const sides = outside([{ id: "under-field", box: box(100, -10) }], { x: 0, y: 0, zoom: 1 }, room);
  expect(sides.get("top")).toEqual({ count: 1, nearest: "under-field" });
  expect(outside([{ id: "seen", box: box(100, -10) }], { x: 0, y: 200, zoom: 2 }, room).size).toBe(
    0,
  );
});

it("stands a pill in its edge's gutter, clear of everything drawn, or not at all", () => {
  const overlaps = (
    a: { x: number; y: number },
    b: { x: number; y: number; width: number; height: number },
  ) =>
    a.x < b.x + b.width &&
    a.x + PILL.width > b.x &&
    a.y < b.y + b.height &&
    a.y + PILL.height > b.y;
  const middle = (room.top + room.height - room.bottom - PILL.height) / 2;
  expect(pillSpot("left", room, [])).toEqual({ x: PILL.gutter, y: middle });
  expect(pillSpot("right", room, [])?.x).toBe(room.width - PILL.gutter - PILL.width);

  const card = { x: 0, y: middle - 40, width: 300, height: 120 };
  const moved = pillSpot("left", room, [card])!;
  expect(overlaps(moved, card)).toBe(false);
  expect(
    moved.y >= card.y + card.height + PILL.gap || moved.y + PILL.height <= card.y - PILL.gap,
  ).toBe(true);

  const wall = { x: 0, y: 0, width: 200, height: room.height };
  expect(pillSpot("left", room, [wall])).toBeNull();
  const across = { x: 0, y: 0, width: room.width, height: room.height };
  for (const side of ["left", "right", "top", "bottom"] as const)
    expect(pillSpot(side, room, [across])).toBeNull();
});

it("reads a canvas box on screen through the camera", () => {
  expect(
    onScreen({ x: 100, y: 50, width: 200, height: 100 }, { x: -20, y: 10, zoom: 0.5 }),
  ).toEqual({
    x: 30,
    y: 35,
    width: 100,
    height: 50,
  });
});
