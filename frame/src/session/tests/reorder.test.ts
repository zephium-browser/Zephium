import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { Reorder } from "../reorder";

beforeEach(() => {
  vi.stubGlobal("document", { documentElement: {} });
  vi.stubGlobal("getComputedStyle", () => ({ getPropertyValue: () => "200ms" }));
});

afterEach(() => {
  vi.unstubAllGlobals();
});

function drag(from: number, start: number, end: number, heights = [40, 40, 40, 40, 40]) {
  let bottom = 0;
  const rows = heights.map((height, index) => {
    const top = bottom;
    bottom += height;
    return {
      dataset: { zephiumTabId: String(index) },
      style: {},
      getAttribute: (name: string) => (name === "data-motion-key" ? `tab:${index}` : null),
      getClientRects: () => [{}],
      getBoundingClientRect: () => ({
        top,
        bottom: top + height,
        height,
        width: 200,
        left: 0,
        right: 200,
      }),
    };
  });
  const list = { querySelectorAll: () => rows } as unknown as HTMLElement;
  const reorder = Reorder.begin(list, `tab:${from}`, start);
  if (!reorder) throw new Error("reorder did not begin");
  expect(reorder.update(100, end)).toBe(true);
  return reorder.target();
}

it("drops before the first row or after the last row at the travel limits", () => {
  expect(drag(3, 150, -20)).toEqual({ changed: true, before: "0" });
  expect(drag(1, 60, 220)).toEqual({ changed: true, before: null });
});

it("reaches both ends when tabs and folders have different heights", () => {
  expect(drag(1, 52, 0, [34, 36])).toEqual({ changed: true, before: "0" });
  expect(drag(0, 17, 70, [34, 36])).toEqual({ changed: true, before: null });
});

it("crosses a row exactly at its centre in either direction", () => {
  expect(drag(1, 60, 20)).toEqual({ changed: true, before: "0" });
  expect(drag(0, 20, 60)).toEqual({ changed: true, before: "2" });
});

it("keeps a row in place when the pointer does not move", () => {
  expect(drag(3, 150, 150)).toEqual({ changed: false, before: null });
});
