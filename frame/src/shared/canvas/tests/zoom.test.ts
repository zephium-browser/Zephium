import { describe, expect, it } from "vitest";
import { ARRIVAL, frameArrival } from "../camera";
import { clampZoom, stepZoom, wheelFactor, zoomAt, zoomKeyDirection } from "../zoom";

const RANGE = { min: 0.25, max: 2 };
const key = (
  key: string,
  mods: { metaKey?: boolean; ctrlKey?: boolean; altKey?: boolean } = {},
) => ({
  key,
  metaKey: false,
  ctrlKey: false,
  altKey: false,
  ...mods,
});

describe("canvas zoom", () => {
  it("keeps the canvas point under the anchor still", () => {
    const view = { x: 100, y: 50, zoom: 1 };
    const anchor = { x: 400, y: 300 };
    const next = zoomAt(view, 2, anchor, RANGE);
    const under = (v: typeof view) => ({
      x: (anchor.x - v.x) / v.zoom,
      y: (anchor.y - v.y) / v.zoom,
    });
    expect(next.zoom).toBe(2);
    expect(under(next)).toEqual(under(view));
  });

  it("clamps to the range and returns the same view when nothing changes", () => {
    const view = { x: 0, y: 0, zoom: 2 };
    expect(zoomAt(view, 5, { x: 10, y: 10 }, RANGE)).toBe(view);
    expect(zoomAt({ x: 0, y: 0, zoom: 1 }, 0.01, { x: 0, y: 0 }, RANGE).zoom).toBe(0.25);
    expect(clampZoom(Number.NaN, RANGE)).toBe(0.25);
  });

  it("steps through round levels from wherever a pinch left it", () => {
    expect(stepZoom(1, 1, RANGE)).toBe(1.25);
    expect(stepZoom(1, -1, RANGE)).toBe(0.8);
    expect(stepZoom(0.9, 1, RANGE)).toBe(1);
    expect(stepZoom(0.9, -1, RANGE)).toBe(0.8);
    expect(stepZoom(2, 1, RANGE)).toBe(2);
    expect(stepZoom(0.6, -1, { min: 0.6, max: 1.5 })).toBe(0.6);
  });

  it("bounds one wheel event to about a step and reads lines and pages", () => {
    expect(wheelFactor(-4, 0)).toBeGreaterThan(1);
    expect(wheelFactor(4, 0)).toBeLessThan(1);
    expect(wheelFactor(-1000, 0)).toBeCloseTo(2 ** 0.25);
    expect(wheelFactor(3, 1)).toBeCloseTo(2 ** -0.25);
    expect(wheelFactor(Number.NaN, 0)).toBe(1);
  });

  it("reads the keymap's zoom commands and the default keys with the primary modifier", () => {
    expect(zoomKeyDirection(key("="), "zoom.in", true)).toBe(1);
    expect(zoomKeyDirection(key("-"), "zoom.out", false)).toBe(-1);
    expect(zoomKeyDirection(key("0"), "zoom.reset", true)).toBe(0);
    expect(zoomKeyDirection(key("=", { metaKey: true }), null, true)).toBe(1);
    expect(zoomKeyDirection(key("-", { ctrlKey: true }), null, false)).toBe(-1);
    expect(zoomKeyDirection(key("=", { ctrlKey: true }), null, true)).toBeNull();
    expect(zoomKeyDirection(key("=", { metaKey: true, altKey: true }), null, true)).toBeNull();
    expect(zoomKeyDirection(key("=", { metaKey: true }), "tab.new", true)).toBeNull();
  });
});

describe("arrival framing", () => {
  const room = { width: 1400, height: 900, top: 120, bottom: 80 };

  it("stands the trunk at the start, centred between the field and the toolbar", () => {
    const view = frameArrival({ x: 0, y: 0, width: 900, height: 400 }, { x: 0, y: 200 }, room);
    expect(view.zoom).toBe(1);
    expect(view.x).toBe(ARRIVAL.start);
    const top = room.top + ARRIVAL.top;
    const bottom = room.height - room.bottom - ARRIVAL.air;
    expect(200 * view.zoom + view.y).toBe((top + bottom) / 2);
  });

  it("zooms out until the first ring fits, but never past the floor", () => {
    const wide = frameArrival({ x: 0, y: 0, width: 1800, height: 400 }, { x: 0, y: 200 }, room);
    expect(wide.zoom).toBeLessThan(1);
    expect(wide.zoom).toBeGreaterThanOrEqual(ARRIVAL.least);
    expect(ARRIVAL.start + 1800 * wide.zoom).toBeLessThanOrEqual(room.width - ARRIVAL.air + 0.01);
    const huge = frameArrival({ x: 0, y: 0, width: 9000, height: 3000 }, { x: 0, y: 1500 }, room);
    expect(huge.zoom).toBe(ARRIVAL.least);
  });

  it("fits a tall ring above and below the trunk", () => {
    const view = frameArrival({ x: 0, y: 0, width: 600, height: 1000 }, { x: 0, y: 500 }, room);
    const top = room.top + ARRIVAL.top;
    const bottom = room.height - room.bottom - ARRIVAL.air;
    expect(view.y).toBeGreaterThanOrEqual(top - 0.01);
    expect(1000 * view.zoom + view.y).toBeLessThanOrEqual(bottom + 0.01);
  });
});
