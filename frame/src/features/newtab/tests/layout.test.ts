import { describe, expect, it } from "vitest";
import { layout } from "../lib/layout";

const FULL = { controls: [32, 28], clock: true, line: true };

describe("layout", () => {
  it.each([
    [720, 800, 532],
    [1280, 800, 560],
    [1920, 1080, 560],
  ])("centres the time block at 40 percent of a %i by %i page", (w, h, notch) => {
    const page = layout(w, h, FULL);
    expect(page.notch.width).toBe(notch);
    expect(page.notch.height).toBe(52);
    expect(page.time?.size).toBe(36);
    const bottom = page.line! + 18;
    expect(Math.abs((page.time!.y + bottom) / 2 - h * 0.4)).toBeLessThanOrEqual(1);
    expect(page.line).toBe(page.time!.y + 43 + 6);
  });

  it("sets the time smaller on a narrow page and keeps the block clear of the notch", () => {
    const page = layout(700, 300, FULL);
    expect(page.time?.size).toBe(28);
    expect(page.time!.y).toBeGreaterThanOrEqual(page.notch.height + 32);
    expect(page.notch.width).toBe(700 - 2 * (12 + 32 + 6 + 28 + 16));
  });

  it("puts the small name beside the notch's leading foot, and drops it without room", () => {
    const page = layout(1280, 800, FULL);
    expect(page.mark).toEqual({ x: 1280 / 2 - 280 - 16 - 14 - 98, y: 19, w: 98, h: 14 });
    expect(layout(720, 800, FULL).mark).toBeNull();
    expect(layout(1280, 800, { ...FULL, wordmark: false }).mark).toBeNull();
  });

  it("gives each control its place in the top corner, level with the field", () => {
    const page = layout(1280, 800, FULL);
    expect(page.controls).toEqual([
      { x: 1280 - 12 - 28 - 6 - 32, y: 12, w: 32, h: 28 },
      { x: 1280 - 12 - 28, y: 12, w: 28, h: 28 },
    ]);
  });

  it("narrows the notch on both sides when a control holds words", () => {
    const page = layout(800, 800, { ...FULL, controls: [140, 28] });
    expect(page.notch.width).toBe(800 - 2 * (12 + 140 + 6 + 28 + 16));
  });

  it("grows the notch with the field's lines", () => {
    expect(layout(1280, 800, { ...FULL, field: 96.4 }).notch.height).toBe(97);
    expect(layout(1280, 800, { ...FULL, field: 0 }).notch.height).toBe(52);
  });

  it("closes up round what is not shown", () => {
    const greetingOnly = layout(1280, 800, { controls: [], clock: false, line: true });
    expect(greetingOnly.time).toBeNull();
    expect(greetingOnly.line).toBe(Math.round(800 * 0.4 - 9));
    const nothing = layout(1280, 800, { controls: [], clock: false, line: false });
    expect(nothing.time).toBeNull();
    expect(nothing.line).toBeNull();
    expect(nothing.controls).toEqual([]);
  });
});
