import { expect, test } from "vitest";
import { overlaps, touches } from "$shared/canvas";
import { blankObject } from "$domain/resources";
import type { WorkEnvironmentSnapshot } from "$shared/ipc/bindings";
import { ownedView } from "../lib/board/objects";
import { ownedObjectSize } from "../lib/card-size";
import { deskView, ownedSize } from "../lib/project-desk-view";
import { environmentStages } from "../lib/project-environment-board";
import { environmentItems, environmentView } from "../lib/project-environment";
import { projection, snapshot } from "./environment-fixtures";

type Data = ReturnType<typeof blankObject>["data"];
const view = (kind: "checklist" | "table" | "calendar", change?: (data: Data) => Data) => {
  const blank = blankObject(kind);
  return ownedView(kind, blank.title, change ? change(blank.data) : blank.data)!;
};
const items = (count: number) => (data: Data) =>
  data.kind === "list"
    ? { ...data, items: Array.from({ length: count }, (_, at) => ({ title: `Item ${at + 1}` })) }
    : data;

test("a fresh block opens at a size it reads at, not at the agent's full calendar", () => {
  const calendar = ownedObjectSize(view("calendar"));
  expect(calendar.width).toBeGreaterThanOrEqual(480);
  expect(calendar.width).toBeLessThanOrEqual(560);
  expect(calendar.height).toBeGreaterThanOrEqual(340);
  expect(calendar.height).toBeLessThanOrEqual(480);
  const checklist = ownedObjectSize(view("checklist"));
  expect(checklist.width).toBeGreaterThanOrEqual(320);
  expect(checklist.min).toBe(320);
  expect(checklist.height).toBeLessThan(140);
  const table = ownedObjectSize(view("table"));
  expect(table.width).toBeGreaterThanOrEqual(320);
  expect(table.width).toBeLessThanOrEqual(480);
});

test("a saved block keeps its size, never narrower than it reads and always tall enough", () => {
  expect(ownedSize(view("calendar"), { width: 904, height: 653 })).toEqual({
    width: 904,
    height: 653,
  });
  const legacy = ownedSize(view("checklist", items(1)), { width: 120, height: 80 });
  expect(legacy.width).toBe(320);
  expect(legacy.height).toBeGreaterThan(80);
  const grown = ownedSize(view("checklist", items(12)), { width: 360, height: 104 });
  expect(grown.width).toBe(360);
  expect(grown.height).toBeGreaterThan(12 * 32);
  expect(ownedSize(view("checklist"), { width: 360, height: 104 }, 260).height).toBe(260);
  expect(ownedSize(view("checklist"), { width: 360, height: 300 }, 120).height).toBe(300);
});

const BLOCKS: WorkEnvironmentSnapshot = {
  ...snapshot,
  elements: [
    { id: "list", area: null, reference: { kind: "resource", resource: "list-resource" } },
    { id: "table", area: null, reference: { kind: "resource", resource: "table-resource" } },
  ],
  view: {
    ...snapshot.view,
    placements: [
      { element: "list", x: 0, y: 0, width: 360, height: 104 },
      { element: "table", x: 0, y: 140, width: 360, height: 160 },
    ],
  },
};

function lookup(list: Data) {
  const table = blankObject("table");
  const records = new Map([
    ["list-resource", { title: "Checklist", data: list }],
    ["table-resource", { title: table.title, data: table.data }],
  ]);
  return { get: (id: string) => records.get(id), read: () => true };
}

test("a checklist that grows pushes what stood under it clear instead of drawing over it", () => {
  const list = items(10)(blankObject("checklist").data);
  const owned = lookup(list);
  const placed = environmentItems(BLOCKS, [], [], new Map(), new Map(), owned);
  const own = deskView(BLOCKS, environmentView(BLOCKS), placed, [], undefined);
  const rect = (id: string) => ({
    ...own.positions[id]!,
    ...(own.sizes?.[id] ?? { width: 0, height: 0 }),
  });
  expect(rect("list").height).toBeGreaterThan(104);
  expect(own.positions["list"]).toEqual({ x: 0, y: 0 });
  expect(overlaps(rect("list"), rect("table"))).toBe(false);
});

test("a block without a saved position leaves the task's folded lane clear", () => {
  const saved = BLOCKS.view.placements[1]!;
  const current = { ...BLOCKS, view: { ...BLOCKS.view, placements: [saved] } };
  const owned = lookup(blankObject("checklist").data);
  const placed = environmentItems(current, [], [], new Map(), new Map(), owned);
  const chip = { x: 48, y: 104, width: 560, height: 40 };
  const own = deskView(current, environmentView(current), placed, [], undefined, undefined, [chip]);
  expect(overlaps({ ...own.positions["list"]!, ...own.sizes!["list"]! }, chip)).toBe(false);
  expect(own.positions["table"]).toEqual({ x: saved.x, y: saved.y });
});

test("an answer makes room for a block the person put where it would land", () => {
  const objectives = new Map([["objective", structuredClone(projection)]]);
  const [alone] = environmentStages(snapshot, objectives, {
    deskPositions: { "objective-card": { x: 0, y: 0 } },
  });
  const result = alone!.lane.rects["result-card"]!;
  const block = { x: result.x + 40, y: result.y + 20, width: 516, height: 403 };
  const [stage] = environmentStages(snapshot, objectives, {
    around: { calendar: block },
    deskPositions: { "objective-card": { x: 0, y: 0 } },
  });
  for (const [id, rect] of Object.entries(stage!.lane.rects))
    if (id !== "objective-card") expect(touches(rect, [block], 0), id).toBe(false);
  expect(stage!.lane.rects["objective-card"]).toMatchObject({ x: 0, y: 0 });
});
