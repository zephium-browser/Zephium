import { expect, test } from "vitest";
import { DotCamera } from "../lib/dots";

test("a pan moves only the tiled plane and an identical report does no work", () => {
  const grid = new DotCamera();
  const view = { x: 0, y: 0, zoom: 1 };
  grid.update(view);
  expect(grid.scaled).toBe(true);
  for (let i = 1; i <= 1000; i++) {
    view.x = -i;
    view.y = i;
    grid.update(view);
    expect(grid.moved).toBe(true);
    expect(grid.scaled).toBe(false);
    grid.update(view);
    expect(grid.moved || grid.scaled).toBe(false);
  }
  expect((view.x - grid.offset[0]!) % 18).toBeCloseTo(0);
  expect((view.y - grid.offset[1]!) % 18).toBeCloseTo(0);
});

test("each octave meets the next on the same lattice with constant screen dot radius", () => {
  const grid = new DotCamera();
  for (const boundary of [0.25, 0.5, 1, 2]) {
    grid.update({ x: 0, y: 0, zoom: boundary - 1e-8 });
    expect((grid.tile.scale * 18) / 2).toBeCloseTo(18);
    expect(grid.tile.radius * grid.tile.scale).toBeCloseTo(0.8);
    expect(grid.tile.opacity).toBe("1");
    grid.update({ x: 0, y: 0, zoom: boundary });
    expect(grid.tile).toEqual({ scale: 1, radius: 0.8, opacity: "0" });
  }
  grid.update({ x: 0, y: 0, zoom: 1.5 });
  expect(grid.tile.opacity).toBe("0.5");
});

test("malformed cameras leave the last transform in place", () => {
  const grid = new DotCamera();
  grid.update(null);
  for (const zoom of [0, NaN, Infinity, -1, 0.19, 2.01]) grid.update({ x: 100, y: 0, zoom });
  grid.update({ x: Infinity, y: 12, zoom: 1 });
  grid.update({ x: 42, y: NaN, zoom: 0.5 });
  expect(grid.tile).toEqual({ scale: 1, radius: 0.8, opacity: "0" });
  expect([...grid.offset]).toEqual([0, 0]);
  expect(grid.moved || grid.scaled).toBe(false);
});
