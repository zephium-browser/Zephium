import { expect, test } from "vitest";
import { grid, pack } from "../lib/arrange";
import type { CanvasItem, WorkNode } from "../lib/canvas-model";
import { alignTo, arrange, moveTo, selectedPlacements } from "../lib/selection";

const item = (id: string): CanvasItem => ({ id, title: id, kind: "", detail: "", status: "" });
const card = (id: string, x: number, y: number, parentId?: string): WorkNode => ({
  id,
  type: "work",
  position: { x, y },
  width: 100,
  height: 60,
  data: item(id),
  ...(parentId ? { parentId } : {}),
});
test("a grid of the selection is the arrange grid at its top-left, in reading order", () => {
  const nodes = [card("c", 300, 200), card("a", 40, 20), card("b", 500, 30)];
  const placed = selectedPlacements(["a", "b", "c"], nodes);
  const to = arrange(placed, "grid");
  const expected = grid(
    [
      { width: 100, height: 60 },
      { width: 100, height: 60 },
      { width: 100, height: 60 },
    ],
    { columns: 2, gap: 20, origin: { x: 40, y: 20 } },
  );
  expect(["a", "b", "c"].map((id) => to.get(id))).toEqual(expected.map(({ x, y }) => ({ x, y })));
});

test("row reads left to right, stack top to bottom, tidy packs around the centre", () => {
  const placed = selectedPlacements(["a", "b"], [card("a", 400, 0), card("b", 0, 300)]);
  expect(arrange(placed, "row")).toEqual(
    new Map([
      ["b", { x: 0, y: 0 }],
      ["a", { x: 120, y: 0 }],
    ]),
  );
  expect(arrange(placed, "stack")).toEqual(
    new Map([
      ["a", { x: 0, y: 0 }],
      ["b", { x: 0, y: 80 }],
    ]),
  );
  const packed = pack([placed[0]!, placed[1]!], { x: 0, y: 0, width: 500, height: 360 }, 20);
  expect(arrange(placed, "tidy")).toEqual(
    new Map([
      ["a", { x: packed[0]!.x, y: packed[0]!.y }],
      ["b", { x: packed[1]!.x, y: packed[1]!.y }],
    ]),
  );
  expect(alignTo(placed, "top").get("b")).toEqual({ x: 0, y: 0 });
});

test("a selected block moves to an absolute desk position", () => {
  const nodes = [card("a", 20, 50), card("b", 0, 0)];
  const next = moveTo(nodes, new Map([["a", { x: 100, y: 120 }]]));
  expect(next[0]?.position).toEqual({ x: 100, y: 120 });
  expect(next[1]).toBe(nodes[1]);
});
