import { describe, expect, test } from "vitest";
import { cameraAuthority } from "../camera-authority";
import {
  anchorBelow,
  FLOW,
  FlowStarts,
  foldedOrder,
  frameRun,
  insertionPoint,
  openRun,
  overlaps,
  READ,
  readZoom,
  shows,
  stackColumn,
} from "..";

const runs = [
  { key: "a", at: 1 },
  { key: "b", at: 3 },
  { key: "c", at: 2 },
];
const room = { width: 1200, height: 800, top: 72, bottom: 80 };

describe("one run open", () => {
  test("the newest started is open, unless one was picked since", () => {
    expect(openRun(runs, null)).toBe("b");
    expect(openRun(runs, "a")).toBe("a");
    // A pick that is gone (moved to another desk) falls back to the newest.
    expect(openRun(runs, "gone")).toBe("b");
    expect(openRun([], null)).toBeNull();
    // Two started together: the one listed later.
    expect(openRun([...runs, { key: "d", at: 3 }], null)).toBe("d");
  });

  test("every other run folds, newest first, the open one never among them", () => {
    expect(foldedOrder(runs, "b")).toEqual(["c", "a"]);
    expect(foldedOrder(runs, "a")).toEqual(["b", "c"]);
    expect(foldedOrder(runs, null)).toEqual(["b", "c", "a"]);
  });

  test("a start is a run not seen before; what stood there on the first look is history", () => {
    const starts = new FlowStarts();
    expect(starts.started([])).toBeNull();
    expect(starts.started(runs)).toBeNull();
    expect(starts.started(runs)).toBeNull();
    expect(starts.started([...runs, { key: "d", at: 4 }])).toBe("d");
    // Several at once: the newest of them.
    expect(
      starts.started([...runs, { key: "d", at: 4 }, { key: "e", at: 6 }, { key: "f", at: 5 }]),
    ).toBe("e");
    starts.reset();
    expect(starts.started([...runs, { key: "g", at: 9 }])).toBeNull();
  });
});

describe("where things stand", () => {
  test("stacks stand in one column left of the open run, the top one level with its head", () => {
    const anchor = { x: 0, y: 400 };
    const level = 444;
    const column = stackColumn(["c", "a", "x"], anchor, level);
    const [top, next, last] = ["c", "a", "x"].map((key) => column.get(key)!);
    expect(top!.x + top!.width).toBe(anchor.x - FLOW.aside);
    expect(top!.y + top!.height / 2).toBe(level);
    expect(next!.y).toBe(top!.y + FLOW.stack.height + FLOW.gap);
    expect(new Set([top!.x, next!.x, last!.x]).size).toBe(1);
    for (const box of [top!, next!, last!]) expect(box).toMatchObject(FLOW.stack);
  });

  test("the open run starts clear below the person's things, which never move", () => {
    const size = { width: 900, height: 400 };
    expect(anchorBelow(size, [])).toEqual({ x: 0, y: 0 });
    const things = [
      { x: 100, y: 0, width: 300, height: 200 },
      { x: 600, y: 180, width: 300, height: 300 },
      { x: 4000, y: 0, width: 300, height: 3000 },
    ];
    const at = anchorBelow(size, things);
    expect(at.x).toBe(0);
    expect(at.y).toBeGreaterThanOrEqual(180 + 300 + FLOW.below);
    for (const thing of things.slice(0, 2)) expect(overlaps({ ...at, ...size }, thing)).toBe(false);
    // A drawn box passed as the size: only its extent counts, never where it stands now.
    const drawn = { x: 300, y: 40, ...size };
    expect(anchorBelow(drawn, things)).toEqual(at);
  });

  test("what the person adds lands under the open run, after what is already in that row", () => {
    const open = { x: 0, y: 0, width: 900, height: 500 };
    const size = { width: 320, height: 200 };
    const first = insertionPoint(open, size, [open], { x: 9, y: 9 });
    expect(first).toEqual({ x: 0, y: Math.ceil((500 + FLOW.below) / 8) * 8 });
    const placed = { ...first, ...size };
    const second = insertionPoint(open, size, [open, placed], { x: 9, y: 9 });
    expect(second.y).toBe(first.y);
    expect(second.x).toBeGreaterThanOrEqual(placed.x + placed.width + FLOW.row);
    expect(overlaps({ ...second, ...size }, placed)).toBe(false);
    const moved = { ...placed, x: 9999 };
    expect(insertionPoint(open, moved, [open, placed], { x: 9, y: 9 })).toEqual(second);
    // Nothing open: where the caller says.
    expect(insertionPoint(null, size, [], { x: 40, y: 60 })).toEqual({ x: 40, y: 60 });
  });
});

describe("reading the open run", () => {
  test("reads at 100%, and never under 80% to take a wide run in", () => {
    expect(readZoom({ x: 0, y: 0, width: 600, height: 400 }, room, null)).toBe(1);
    expect(readZoom({ x: 0, y: 0, width: 1240, height: 400 }, room, null)).toBeCloseTo(
      (room.width - READ.air * 2) / 1240,
    );
    expect(readZoom({ x: 0, y: 0, width: 6000, height: 400 }, room, null)).toBe(READ.least);
    // A tall run comes in whole as far as the floor allows; past it, it is read from its top.
    const down = room.height - room.top - room.bottom - READ.air * 2;
    expect(readZoom({ x: 0, y: 0, width: 600, height: down / 0.9 }, room, null)).toBeCloseTo(0.9);
    expect(readZoom({ x: 0, y: 0, width: 600, height: 4000 }, room, null)).toBe(READ.least);
  });

  test("the person's zoom is theirs: the desk reads at it, however far out", () => {
    const run = { x: 0, y: 0, width: 600, height: 400 };
    expect(readZoom(run, room, 0.35)).toBe(0.35);
    expect(readZoom(run, room, 1.6)).toBe(1.6);
    expect(readZoom(run, room, Number.NaN)).toBe(1);
  });

  test("its top stands under the field, centred across when it fits, from its start when not", () => {
    const narrow = { x: 200, y: 900, width: 600, height: 400 };
    const view = frameRun(narrow, room, 1);
    expect(narrow.y * view.zoom + view.y).toBe(room.top + READ.air);
    expect(narrow.x + view.x).toBe((room.width - narrow.width) / 2);
    const wide = { x: -300, y: 0, width: 3000, height: 400 };
    const from = frameRun(wide, room, READ.least);
    expect(wide.x * READ.least + from.x).toBe(READ.air);
    const lead = FLOW.stack.width + FLOW.aside;
    // Both fit: the stacks and the run in view together.
    const withStacks = frameRun(narrow, room, 1, lead, FLOW.aside);
    expect((narrow.x - lead) * 1 + withStacks.x).toBeGreaterThanOrEqual(READ.air);
    expect((narrow.x + narrow.width) * 1 + withStacks.x).toBeLessThanOrEqual(room.width - READ.air);
    // Only the run fits: it stands whole, the stacks wholly out of view, never cut at the edge.
    const roomy = { x: 0, y: 0, width: 1000, height: 400 };
    const tight = frameRun(roomy, room, 1, lead, FLOW.aside);
    expect(roomy.x + tight.x).toBeGreaterThanOrEqual(0);
    expect(roomy.width + roomy.x + tight.x).toBeLessThanOrEqual(room.width - READ.air);
    expect(roomy.x - FLOW.aside + tight.x).toBeLessThanOrEqual(0);
    // Too wide to fit anyway: the stacks come in, the run read from after them.
    const behind = frameRun(wide, room, READ.least, lead, FLOW.aside);
    expect((wide.x - lead) * READ.least + behind.x).toBeCloseTo(READ.air);
    expect(shows(narrow, view, room)).toBe(true);
    expect(shows(narrow, { ...view, y: view.y - 2000 }, room)).toBe(false);
  });

  test("no zoom snap: a system move after the person zoomed keeps their zoom", () => {
    const authority = cameraAuthority(undefined, () => {});
    const run = { x: 0, y: 0, width: 2400, height: 900 };
    authority.choose(0.42);
    const view = frameRun(run, room, readZoom(run, room, authority.chosen));
    expect(view.zoom).toBe(0.42);
    expect(authority.keep(view, { x: 0, y: 0 }).zoom).toBe(0.42);
    // Before they chose, the system never goes below the reading floor however wide the run.
    const fresh = cameraAuthority(undefined, () => {});
    expect(readZoom(run, room, fresh.chosen)).toBeGreaterThanOrEqual(READ.least);
  });
});
