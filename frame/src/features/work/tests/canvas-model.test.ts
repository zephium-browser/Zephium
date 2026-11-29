import { expect, test } from "vitest";
import {
  applyRemoteView,
  reconcileNodes,
  sanitizeScene,
  validScene,
  validViewport,
  type CanvasItem,
} from "../lib/canvas-model";
const item = (id: string): CanvasItem => ({
  id,
  title: id,
  kind: "Resource",
  detail: "Description",
  status: "Ready",
});
test("a semantic update preserves unrelated identity and user geometry", () => {
  const items = [item("one"), item("two")];
  const previous = reconcileNodes([], items);
  previous[0]!.position = { x: 12, y: 27 };
  const next = reconcileNodes(previous, [{ ...items[0]!, status: "Needs review" }, items[1]!]);
  expect(next[1]).toBe(previous[1]);
  expect(next[0]!.position).toEqual({ x: 12, y: 27 });
  expect(next[0]!.ariaLabel).toContain("Needs review");
  expect(reconcileNodes(next, [{ ...items[0]!, status: "Needs review" }, items[1]!])).toBe(next);
});
test("rejects duplicate identities, oversized scenes and dangling relationships", () => {
  expect(validScene([item("same"), item("same")], [])).toBe(false);
  expect(
    validScene(
      Array.from({ length: 501 }, (_, i) => item(String(i))),
      [],
    ),
  ).toBe(false);
  expect(
    validScene(
      [item("one")],
      [{ id: "link", source: "one", target: "missing", kind: "reference" }],
    ),
  ).toBe(false);
});
test("a scene the canvas could not draw is repaired instead of hidden", () => {
  const long = { ...item("finding"), title: "t".repeat(900), detail: "d".repeat(5000) };
  const scene = sanitizeScene(
    [long, item("one"), item("one"), { ...item(""), title: "nameless" }],
    [
      { id: "dangling", source: "one", target: "gone", kind: "reference" },
      { id: "self", source: "one", target: "one", kind: "reference" },
      { id: "kept", source: "finding", target: "one", kind: "supports" },
      { id: "kept", source: "one", target: "finding", kind: "supports" },
    ],
  );
  expect(scene.items.map((entry) => entry.id)).toEqual(["finding", "one"]);
  expect(scene.items[0]!.title).toHaveLength(512);
  expect(scene.items[0]!.detail).toHaveLength(2048);
  expect(scene.links.map((link) => [link.id, link.source])).toEqual([["kept", "finding"]]);
  expect(validScene(scene.items, scene.links)).toBe(true);
});
test("invalid persisted geometry cannot reach the canvas", () => {
  expect(validViewport({ x: Infinity, y: 0, zoom: 1 })).toBeUndefined();
  expect(validViewport({ x: 0, y: 0, zoom: 9 })).toBeUndefined();
  const nodes = reconcileNodes([], [item("a")], { a: { x: NaN, y: 1 } });
  expect(nodes[0]!.position).toEqual({ x: 80, y: 120 });
});
test("a large unchanged scene shares all its node objects", () => {
  const items = Array.from({ length: 500 }, (_, i) => item(String(i)));
  const nodes = reconcileNodes([], items);
  expect(reconcileNodes(nodes, items)).toBe(nodes);
});

test("new items do not overlap retained arrangements after another item is removed", () => {
  const previous = reconcileNodes([], [item("a"), item("b")]);
  const next = reconcileNodes(previous, [item("b"), item("c")]);
  expect(next[0]).toBe(previous[1]);
  expect(next[1]!.position).not.toEqual(next[0]!.position);
});

test("restored origin remains user-owned while new placements clear chrome", () => {
  const nodes = reconcileNodes([], [item("saved"), item("new")], { saved: { x: 0, y: 0 } });
  expect(nodes[0]!.position).toEqual({ x: 0, y: 0 });
  expect(nodes[1]!.position.y).toBeGreaterThanOrEqual(120);
});

test("a task member keeps absolute coordinates when a legacy snapshot includes an area frame", () => {
  const nodes = reconcileNodes([], [{ ...item("a"), area: "task" }], { a: { x: 60, y: 90 } });
  expect(nodes).toHaveLength(1);
  expect(nodes[0]?.parentId).toBeUndefined();
  expect(nodes[0]?.position).toEqual({ x: 60, y: 90 });
  const remote = applyRemoteView(
    nodes,
    {
      positions: { a: { x: 120, y: 220 } },
      areas: { task: { x: 180, y: 90, width: 640, height: 420 } },
      viewport: { x: 0, y: 0, zoom: 1 },
    },
    new Set(["a"]),
  );
  expect(remote[0]?.position).toEqual({ x: 120, y: 220 });
});
