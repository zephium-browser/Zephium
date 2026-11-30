import { describe, expect, test } from "vitest";
import { actualSize, fitContent, fitZoom, OPENING } from "..";

const room = { width: 1200, height: 800, top: 100, bottom: 80 };

describe("desk framing", () => {
  test("content that reads at 100% is centred in the band the chrome leaves", () => {
    const content = { x: 400, y: 300, width: 600, height: 300 };
    expect(fitZoom(content, room)).toBe(1);
    expect(fitContent(content, room, OPENING.least)).toEqual({
      x: 300 - 400,
      y: 100 + 160 - 300,
      zoom: 1,
    });
  });

  test("larger content is seen from as far as it takes to hold it whole", () => {
    const content = { x: 0, y: 0, width: 2208, height: 400 };
    expect(fitZoom(content, room)).toBe(0.5);
    const view = fitContent(content, room, 0.2);
    expect(view.zoom).toBe(0.5);
    expect(view.x).toBe(48);
  });

  test("content that cannot be held at the floor keeps its start in view", () => {
    const content = { x: 100, y: 50, width: 9000, height: 4000 };
    expect(fitZoom(content, room)).toBeLessThan(OPENING.least);
    const view = fitContent(content, room, OPENING.least);
    expect(view.zoom).toBe(OPENING.least);
    expect(100 * view.zoom + view.x).toBe(48);
    expect(50 * view.zoom + view.y).toBe(100 + 48);
  });

  test("an empty or degenerate box never divides by zero", () => {
    const view = fitContent({ x: 10, y: 10, width: 0, height: 0 }, room, 0.2);
    expect(Number.isFinite(view.x) && Number.isFinite(view.y)).toBe(true);
    expect(view.zoom).toBe(1);
  });
});

describe("actual size", () => {
  const middle = { x: 600, y: 410 };
  const at = (view: { x: number; y: number; zoom: number }, point: { x: number; y: number }) => ({
    x: point.x * view.zoom + view.x,
    y: point.y * view.zoom + view.y,
  });

  test("the point in the middle stays put while it lies on something", () => {
    const view = { x: 100, y: 50, zoom: 0.2 };
    const point = { x: (middle.x - view.x) / view.zoom, y: (middle.y - view.y) / view.zoom };
    const box = { x: point.x - 100, y: point.y - 100, width: 200, height: 200 };
    const next = actualSize(view, room, [box]);
    expect(next.zoom).toBe(1);
    expect(at(next, point)).toEqual(middle);
  });

  test("with nothing under the middle, the nearest thing comes to it", () => {
    const view = { x: 0, y: 0, zoom: 0.2 };
    const near = { x: 4000, y: 2000, width: 400, height: 200 };
    const far = { x: 20000, y: 20000, width: 400, height: 200 };
    const next = actualSize(view, room, [far, near]);
    expect(next.zoom).toBe(1);
    expect(at(next, { x: near.x + 200, y: near.y + 100 })).toEqual(middle);
  });

  test("an empty desk zooms about the middle", () => {
    const view = { x: 0, y: 0, zoom: 0.5 };
    const next = actualSize(view, room, []);
    expect(next.zoom).toBe(1);
    expect(at(next, { x: middle.x / 0.5, y: middle.y / 0.5 })).toEqual(middle);
  });
});
