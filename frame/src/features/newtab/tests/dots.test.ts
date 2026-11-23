import { describe, expect, test } from "vitest";
import { ALPHA_STEPS, MAX_DOTS, MAX_SIDE, groundDots, type Ground } from "../lib/dots";

type Dot = { x: number; y: number; a: number };

const read = (dots: Float32Array) => {
  const out: Dot[] = [];
  for (let at = 0; at < dots.length; at += 3)
    out.push({ x: dots[at]!, y: dots[at + 1]!, a: dots[at + 2]! });
  return out;
};

const empty = (width: number, height: number): Ground => ({
  width,
  height,
  focus: { x: width / 2, y: height / 2, rx: width * 0.4, ry: height * 0.4 },
});

const desk = (x: number, y: number, zoom = 1): Ground => ({
  ...empty(1200, 800),
  view: { x, y, zoom },
});

const ink = (dots: Dot[]) => dots.reduce((sum, dot) => sum + dot.a, 0);
const at = (dots: Dot[], x: number, y: number) =>
  dots.find((dot) => dot.x === x && dot.y === y)?.a ?? 0;

describe("ground dots", () => {
  test.each([
    [0, 400],
    [400, 0],
    [-5, 10],
    [Number.NaN, 400],
  ])("draws nothing at %s × %s", (width, height) => {
    expect(groundDots(empty(width, height))).toHaveLength(0);
  });

  test("the light sets opacity without moving the grid", () => {
    const ground = empty(1200, 800);
    const dots = read(groundDots(ground));
    const near = dots.filter((dot) => Math.hypot(dot.x - 600, dot.y - 400) < 160);
    const far = dots.filter((dot) => dot.x < 120 || dot.x > 1080);
    expect(near.length).toBeGreaterThan(0);
    expect(far.length).toBeGreaterThan(0);
    expect(ink(near) / near.length).toBeGreaterThan(ink(far) / far.length);
    for (const { a } of dots) {
      expect(Number.isInteger(a)).toBe(true);
      expect(a).toBeGreaterThanOrEqual(1);
      expect(a).toBeLessThanOrEqual(ALPHA_STEPS);
    }
    const focus = { x: 369, y: 405, rx: 180, ry: 180 };
    const left = read(groundDots({ ...ground, focus }));
    const right = read(groundDots({ ...ground, focus: { ...focus, x: 819 } }));
    expect(at(left, 369, 405)).toBe(ALPHA_STEPS);
    expect(at(right, 819, 405)).toBe(ALPHA_STEPS);
    expect(at(left, 819, 405)).toBeLessThan(at(right, 819, 405));
    expect(at(right, 369, 405)).toBeLessThan(at(left, 369, 405));
    expect(groundDots({ ...ground, focus: null })).toHaveLength(0);
  });

  test("dots stand at unique cell centres on an even grid", () => {
    const dots = read(groundDots(empty(1200, 800)));
    expect(dots.length).toBeGreaterThan(100);
    expect(new Set(dots.map(({ x, y }) => `${x},${y}`)).size).toBe(dots.length);
    for (const { x, y } of dots) {
      expect(x % 18).toBe(9);
      expect(y % 18).toBe(9);
    }
    for (const x of [567, 585, 603, 621, 639]) expect(at(dots, x, 405)).toBeGreaterThan(0);
  });

  test("zoomed out the coarse grid stays evenly spaced and the finer grid fades", () => {
    // At this zoom the stride is four, with no finer dots yet contributing.
    const dots = read(groundDots(desk(150, 150, 0.25)));
    expect(dots.length).toBeGreaterThan(100);
    for (const { x, y } of dots) {
      expect((x - 152.25) / 18).toBe(Math.round((x - 152.25) / 18));
      expect((y - 152.25) / 18).toBe(Math.round((y - 152.25) / 18));
    }
    for (const zoom of [0.84, 0.42, 0.21]) {
      const above = ink(read(groundDots(desk(150, 150, zoom))));
      const below = ink(read(groundDots(desk(150, 150, zoom - 0.02))));
      expect(Math.abs(above - below) / above).toBeLessThan(0.15);
    }
  });

  test("light follows an ellipse without alpha rings", () => {
    const focus = { x: 801, y: 801, rx: 400, ry: 200 };
    const dots = read(groundDots({ width: 1600, height: 1600, focus }));
    for (const offset of [72, 144, 216]) {
      const horizontal = at(dots, focus.x + offset * 2, focus.y);
      expect(horizontal).toBeGreaterThan(0);
      expect(at(dots, focus.x - offset * 2, focus.y)).toBe(horizontal);
      expect(at(dots, focus.x, focus.y + offset)).toBe(horizontal);
      expect(at(dots, focus.x, focus.y - offset)).toBe(horizontal);
      expect(horizontal).toBeLessThan(at(dots, focus.x, focus.y + offset - 36));
    }
  });

  test("panning moves the dots with the desk without changing their world positions", () => {
    const inWorld = (dots: Dot[], x: number, y: number) =>
      dots
        .map((dot) => ({ x: dot.x - x, y: dot.y - y }))
        .filter((dot) => dot.x > 300 && dot.x < 700 && dot.y > 160 && dot.y < 430);
    const before = inWorld(read(groundDots(desk(100, 100))), 100, 100);
    const after = inWorld(read(groundDots(desk(60, 80))), 60, 80);
    expect(before.length).toBeGreaterThan(50);
    expect(after).toEqual(before);
  });

  test("at intermediate zoom the extra dots stay fainter than the coarse grid", () => {
    const near = read(groundDots(desk(150, 150, 1)));
    const far = read(groundDots(desk(150, 150, 0.3)));
    const strong = (dots: Dot[]) => dots.filter(({ a }) => a >= ALPHA_STEPS / 2).length;
    expect(far.length).toBeGreaterThan(near.length);
    expect(strong(far)).toBeGreaterThan(0);
    expect(strong(far)).toBeLessThan(strong(near));
    // With no thinning the count would grow by roughly the inverse square of zoom.
    expect(far.length).toBeLessThan(near.length / 0.3 ** 2 / 3);
  });

  test("the notch and the day's figures each clear their dots with a soft margin", () => {
    const ground: Ground = {
      width: 1000,
      height: 700,
      focus: { x: 495, y: 171, rx: 1000, ry: 1000 },
    };
    const notch = { x: 297, y: 0, width: 396, height: 54 };
    const day = { x: 297, y: 189, width: 396, height: 108 };
    const plain = read(groundDots(ground));
    const cleared = read(groundDots({ ...ground, clear: [notch, day] }));
    for (const { x, y, width, height } of [notch, day]) {
      const inside = (dot: Dot) =>
        dot.x >= x && dot.x <= x + width && dot.y >= y && dot.y <= y + height;
      expect(plain.some(inside)).toBe(true);
      expect(cleared.some(inside)).toBe(false);
    }
    for (const y of [63, 315]) {
      expect(at(cleared, 495, y)).toBeGreaterThan(0);
      expect(at(cleared, 495, y)).toBeLessThan(at(plain, 495, y));
    }
    expect(at(cleared, 495, 369)).toBe(at(plain, 495, 369));
    expect(at(cleared, 495, 369)).toBeGreaterThan(0);
  });

  test("the same ground draws the same dots every time", () => {
    expect(groundDots(desk(10, 20, 0.8))).toEqual(groundDots(desk(10, 20, 0.8)));
  });

  test("a huge window is capped and no dot leaves the ground at any tested camera", () => {
    const huge = {
      width: Infinity,
      height: 1e6,
      focus: { x: MAX_SIDE / 2, y: MAX_SIDE / 2, rx: MAX_SIDE, ry: MAX_SIDE },
    };
    expect(groundDots(huge)).toHaveLength(MAX_DOTS * 3);
    for (const ground of [
      huge,
      { ...huge, view: { x: 0, y: 0, zoom: 0.02 } },
      desk(-37, 140, 0.3),
      desk(31, -19, 1.9),
    ]) {
      const dots = read(groundDots(ground));
      expect(dots.length).toBeGreaterThan(0);
      expect(dots.length).toBeLessThanOrEqual(MAX_DOTS);
      expect(
        dots.every(
          ({ x, y }) =>
            x >= 0 &&
            y >= 0 &&
            x <= Math.min(ground.width, MAX_SIDE) &&
            y <= Math.min(ground.height, MAX_SIDE),
        ),
      ).toBe(true);
    }
  });

  test("an invalid camera falls back to the stationary ground", () => {
    const fallback = groundDots(empty(1200, 800));
    expect(fallback.length).toBeGreaterThan(0);
    expect(groundDots(desk(Number.NaN, Infinity, -1))).toEqual(fallback);
    expect(groundDots(desk(0, 0, 0.01))).toEqual(fallback);
  });
});
