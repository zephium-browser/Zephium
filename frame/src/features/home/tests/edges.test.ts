import { expect, it } from "vitest";
import { outside } from "../lib/edges";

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
