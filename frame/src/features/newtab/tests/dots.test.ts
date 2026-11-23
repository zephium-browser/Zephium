import { describe, expect, test } from "vitest";
import { ALPHA_STEPS, MAX_DOTS, MAX_SIDE, groundDots, type Ground } from "../lib/dots";

type Dot = { x: number; y: number; a: number };

const read = (dots: Float32Array) => {
  const out: Dot[] = [];
  for (let at = 0; at < dots.length; at += 3)
    out.push({ x: dots[at]!, y: dots[at + 1]!, a: dots[at + 2]! });
  return out;
};

/** The least distance between two dots, read cell by cell. */
function nearest(dots: Dot[]): number {
  const grid = new Map<string, Dot[]>();
  const key = (x: number, y: number) => `${Math.floor(x / 20)},${Math.floor(y / 20)}`;
  for (const dot of dots)
    grid.set(key(dot.x, dot.y), [...(grid.get(key(dot.x, dot.y)) ?? []), dot]);
  let least = Infinity;
  for (const dot of dots)
    for (const dx of [-20, 0, 20])
      for (const dy of [-20, 0, 20])
        for (const other of grid.get(key(dot.x + dx, dot.y + dy)) ?? [])
          if (other !== dot) least = Math.min(least, Math.hypot(dot.x - other.x, dot.y - other.y));
  return least;
}

const empty = (width: number, height: number): Ground => ({
  width,
  height,
  focus: { x: width / 2, y: height / 2, rx: width * 0.4, ry: height * 0.4 },
});

const WORK = { x: 0, y: 0, width: 900, height: 500 };
const desk = (x: number, y: number, zoom = 1): Ground => ({
  width: 1200,
  height: 800,
  view: { x, y, zoom },
  work: WORK,
});

describe("ground dots", () => {
  test("an empty or hostile size draws nothing", () => {
    for (const [w, h] of [
      [0, 400],
      [400, 0],
      [-5, 10],
      [Number.NaN, 400],
    ])
      expect(groundDots(empty(w!, h!))).toHaveLength(0);
  });

  test("dense around the work and dissolving outward", () => {
    const dots = read(groundDots(empty(1200, 800)));
    const near = dots.filter((dot) => Math.hypot(dot.x - 600, dot.y - 400) < 160);
    const far = dots.filter((dot) => dot.x < 120 || dot.x > 1080);
    expect(near.length / (Math.PI * 160 * 160)).toBeGreaterThan((far.length / (2 * 120 * 800)) * 2);
    const mean = (list: Dot[]) => list.reduce((sum, dot) => sum + dot.a, 0) / list.length;
    expect(mean(near)).toBeGreaterThan(mean(far));
    for (const dot of dots) {
      expect(Number.isInteger(dot.a)).toBe(true);
      expect(dot.a).toBeGreaterThanOrEqual(1);
      expect(dot.a).toBeLessThanOrEqual(ALPHA_STEPS);
    }
  });

  test("no lattice and no clumps: dots stray round their cells' middles", () => {
    const dots = read(groundDots(empty(1200, 800)));
    const bins = Array.from({ length: 6 }, () => 0);
    for (const dot of dots) {
      const within = (dot.x / 18) % 1;
      expect(within).toBeGreaterThanOrEqual(0.2 - 1e-3);
      expect(within).toBeLessThanOrEqual(0.8 + 1e-3);
      bins[Math.min(5, Math.floor(((within - 0.2) / 0.6) * 6))]! += 1;
    }
    const each = dots.length / 6;
    for (const count of bins) expect(Math.abs(count - each)).toBeLessThan(each * 0.25);
    expect(nearest(dots)).toBeGreaterThanOrEqual(0.4 * 18 - 0.01);
  });

  test("zoomed out the spacing stays even, and the finer set fades rather than pops", () => {
    expect(nearest(read(groundDots(desk(150, 150, 0.25))))).toBeGreaterThanOrEqual(0.4 * 15);
    const ink = (zoom: number) =>
      read(groundDots(desk(150, 150, zoom))).reduce((sum, dot) => sum + dot.a, 0);
    for (const zoom of [0.84, 0.42, 0.21]) {
      const above = ink(zoom);
      const below = ink(zoom - 0.02);
      expect(Math.abs(above - below) / above).toBeLessThan(0.15);
    }
  });

  test("no rings: at one distance the field is denser in some directions than others", () => {
    const dots = read(groundDots(empty(1600, 1600)));
    const sector = (from: number) =>
      dots.filter((dot) => {
        const d = Math.hypot(dot.x - 800, dot.y - 800);
        const angle = Math.atan2(dot.y - 800, dot.x - 800);
        return d > 380 && d < 560 && angle >= from && angle < from + Math.PI / 4;
      }).length;
    const counts = Array.from({ length: 8 }, (_, k) => sector(-Math.PI + (k * Math.PI) / 4));
    expect(Math.max(...counts)).toBeGreaterThan(Math.min(...counts) * 1.25);
  });

  test("the dots belong to the desk: panning moves them with it", () => {
    const inWorld = (dots: Dot[], x: number, y: number) =>
      new Set(
        dots
          .map((dot) => ({ x: dot.x - x, y: dot.y - y }))
          .filter((dot) => dot.x > 200 && dot.x < 800 && dot.y > 100 && dot.y < 500)
          .map((dot) => `${Math.round(dot.x)},${Math.round(dot.y)}`),
      );
    const before = inWorld(read(groundDots(desk(100, 100))), 100, 100);
    const after = inWorld(read(groundDots(desk(60, 80))), 60, 80);
    let shared = 0;
    for (const key of before) if (after.has(key)) shared += 1;
    expect(before.size).toBeGreaterThan(50);
    expect(shared / before.size).toBeGreaterThan(0.9);
  });

  test("zoomed out the field thins rather than crowding the screen", () => {
    const near = groundDots(desk(150, 150, 1)).length / 3;
    const far = groundDots(desk(150, 150, 0.3)).length / 3;
    expect(far).toBeLessThan(near * 2.5);
    expect(far).toBeGreaterThan(0);
  });

  test("the ground opens round the field and is whole again past its margin", () => {
    const field = { x: 300, y: 300, width: 400, height: 80 };
    const dots = read(groundDots({ ...empty(1000, 700), clear: field }));
    const under = dots.filter((dot) => dot.x > 300 && dot.x < 700 && dot.y > 300 && dot.y < 380);
    expect(under).toHaveLength(0);
    const beyond = dots.filter((dot) => dot.y > 280 && dot.y < 400 && dot.x > 780 && dot.x < 900);
    expect(beyond.length).toBeGreaterThan(0);
  });

  test("the same ground draws the same dots every time", () => {
    expect([...groundDots(desk(10, 20, 0.8))]).toEqual([...groundDots(desk(10, 20, 0.8))]);
  });

  test("a huge window or a hostile camera is bounded", () => {
    const dots = groundDots({ ...empty(1e6, 1e6), view: { x: 0, y: 0, zoom: 0.02 } });
    expect(dots.length / 3).toBeLessThanOrEqual(MAX_DOTS);
    for (const dot of read(dots)) {
      expect(dot.x).toBeLessThanOrEqual(MAX_SIDE);
      expect(dot.y).toBeLessThanOrEqual(MAX_SIDE);
    }
    expect(
      groundDots({ ...desk(0, 0), view: { x: Number.NaN, y: Infinity, zoom: -1 } }).length,
    ).toBeGreaterThan(0);
  });
});
