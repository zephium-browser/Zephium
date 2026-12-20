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
    const attributes: Record<string, string> = { "data-motion-key": `tab:${index}` };
    return {
      dataset: attributes,
      style: {},
      getAttribute: (name: string) => attributes[name] ?? null,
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
  const entries = rows(count);
  return {
    querySelectorAll: () => entries,
    getBoundingClientRect: () => ({
      top: 0,
      bottom: count * 40,
      height: count * 40,
      left: 0,
      right: 200,
    }),
  } as unknown as HTMLElement;
}

function drag(from: number, start: number, end: number): number {
  const reorder = Reorder.begin(list(5), `tab:${from}`, start);
  if (!reorder) throw new Error("reorder did not begin");
  const step = end < start ? -10 : 10;
  for (let y = start; step < 0 ? y >= end : y <= end; y += step) reorder.update(100, y);
  return reorder.slot;
}

it("reaches the first row dragging up and the last row dragging down", () => {
  expect(drag(3, 150, -20)).toBe(0);
  expect(drag(1, 60, 220)).toBe(4);
});

it("keeps a row in place when the pointer does not move", () => {
  expect(drag(3, 150, 150)).toBe(3);
});
