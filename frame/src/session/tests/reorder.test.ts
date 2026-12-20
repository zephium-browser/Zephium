import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { Reorder } from "../reorder";

beforeEach(() => {
  vi.stubGlobal("document", { documentElement: {} });
  vi.stubGlobal("getComputedStyle", () => ({ getPropertyValue: () => "200ms" }));
});

afterEach(() => {
  vi.unstubAllGlobals();
});

function rows(count: number): HTMLElement[] {
  return Array.from({ length: count }, (_, index) => {
    return {
      dataset: { zephiumTabId: String(index) },
      style: {},
      getAttribute: (name: string) => (name === "data-motion-key" ? `tab:${index}` : null),
      getClientRects: () => [{}],
      getBoundingClientRect: () => ({
        top: index * 40,
        bottom: index * 40 + 40,
        height: 40,
        width: 200,
        left: 0,
        right: 200,
      }),
    } as unknown as HTMLElement;
  });
}

function list(count: number): HTMLElement {
  return { querySelectorAll: () => rows(count) } as unknown as HTMLElement;
}

function drag(from: number, start: number, end: number) {
  const reorder = Reorder.begin(list(5), `tab:${from}`, start);
  if (!reorder) throw new Error("reorder did not begin");
  expect(reorder.update(100, end)).toBe(true);
  return reorder.target();
}

it("drops before the first row or after the last row at the travel limits", () => {
  expect(drag(3, 150, -20)).toEqual({ changed: true, before: "0" });
  expect(drag(1, 60, 220)).toEqual({ changed: true, before: null });
});

it("keeps a row in place when the pointer does not move", () => {
  expect(drag(3, 150, 150)).toEqual({ changed: false, before: null });
});
