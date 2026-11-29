import { expect, test } from "vitest";
import { stageSnapshot, taskLanes, focusView, zoomFold } from "../lib/workspace/stage";
import type { WorkEnvironmentSnapshot } from "$shared/ipc/bindings";
import { trunkPath } from "$shared/canvas";
import { environmentStages } from "../lib/project-environment-board";
import { projection, snapshot } from "./environment-fixtures";
import { sessionTile } from "./session-fixture";

test("64 tasks share the origin but only the selected task supplies elements and relations", () => {
  const snapshot: WorkEnvironmentSnapshot = {
    version: 1,
    profile: "p",
    id: "d",
    space: "s",
    title: "Desk",
    lifecycle: "active",
    revision: "1",
    areas: Array.from({ length: 64 }, (_, n) => ({ id: String(n), title: String(n) })),
    elements: Array.from({ length: 500 }, (_, n) => ({
      id: String(n),
      area: String(n % 64),
      reference: { kind: "search", search: "s" + n },
    })),
    view: { revision: "1", x: 0, y: 0, zoom_milli: 1000, placements: [] },
    relations: [
      { id: "within", from: "1", to: "65", kind: "uses", origin: { kind: "user" } },
      { id: "outside", from: "1", to: "2", kind: "uses", origin: { kind: "user" } },
    ],
  };
  snapshot.view.areas = [{ area: "2", x: 9000, y: 9000, width: 800, height: 400 }];
  snapshot.view.placements = ["1", "2"].map((element) => ({
    element,
    x: 120,
    y: 160,
    width: 320,
    height: 200,
  }));
  const scope = stageSnapshot(snapshot, { kind: "task", area: "1" }, new Set());
  expect(scope.elements).toHaveLength(8);
  expect(scope.view.areas).toEqual([]);
  expect(scope.view.placements.map((p) => p.element)).toEqual(["1"]);
  expect(scope.relations.map((r) => r.id)).toEqual(["within"]);
  expect(stageSnapshot(snapshot, null, new Set()).elements).toHaveLength(0);
  expect(
    stageSnapshot(snapshot, { kind: "search", element: "s1" }, new Set()).elements.map((e) => e.id),
  ).toEqual(["1"]);
  expect(stageSnapshot(snapshot, { kind: "task", area: "1" }, new Set(["65"])).relations).toEqual(
    [],
  );
});

test("folds only older settled lanes and reserves space for expanded work", () => {
  const tiles = [
    sessionTile("new", "working", 3),
    sessionTile("old", "done", 1),
    sessionTile("middle", "stopped", 2),
  ];
  const lanes = (opened: string[]) => taskLanes([], tiles, [], new Map(), new Set(opened));
  expect(lanes([]).map((l) => [l.folded, l.top])).toEqual([
    [true, 104],
    [true, 156],
    [false, 220],
  ]);
  expect(lanes(["session-request:middle"]).map((l) => [l.folded, l.top])).toEqual([
    [true, 104],
    [false, 168],
    [false, 448],
  ]);
  for (const state of ["needs_you", "failed", "waiting", "starting", "working"] as const) {
    expect(
      taskLanes([], [sessionTile("active", state, 0), ...tiles], [], new Map(), new Set())[0]
        ?.folded,
    ).toBe(false);
  }
});

test("uses the session title when the source has no original request", () => {
  const tile = { ...sessionTile("session", "working", 1), title: "Review the parser", request: "" };
  expect(taskLanes([], [tile], [], new Map(), new Set())[0]?.text).toBe(tile.title);
});

test("camera fits the head and POI only above the legibility floor", () => {
  const room = { width: 1000, height: 800, top: 120, bottom: 72 };
  const head = { x: 0, y: 0, width: 560, height: 80 };
  expect(focusView({ ...head, x: 440 }, head, room).zoom).toBeCloseTo(0.904);
  expect(focusView({ ...head, x: 1600 }, head, room)).toEqual(
    focusView({ ...head, x: 1600 }, null, room),
  );
  expect(focusView({ ...head, x: 440 }, head, room, true).zoom).toBe(1);
});

test("zoom out needs continued input at the threshold within the gesture window", () => {
  const fold = zoomFold();
  expect(fold(0.7, 1, 0)).toBe(false);
  expect(fold(0.45, 0.2, 1)).toBe(false);
  expect(fold(0.4, 0.2, 603)).toBe(false);
  expect(fold(0.4, NaN, 604)).toBe(false);
  expect(fold(0.4, 0.2, 605)).toBe(false);
  expect(fold(0.4, 0.2, 606)).toBe(true);
});

test("a task trunk has a branch ending six units before each anchor", () => {
  const parent = { x: 12, y: 64 };
  expect(trunkPath(parent, [], 12)).toBe("");
  const path = trunkPath(
    parent,
    [
      { x: 48, y: 116 },
      { x: 48, y: 180 },
    ],
    12,
  );
  expect(path).toContain("42,116");
  expect(path).toContain("42,180");
  expect(path).not.toContain(" C ");
});

test("three completed Zephium runs reserve just two chips and one expanded lane", () => {
  const state = structuredClone(projection);
  const execution = state.executions[0]!;
  execution.status = "completed";
  const projections = new Map([["objective", state]]);
  const [base] = environmentStages(snapshot, projections);
  expect(base).toBeDefined();
  const runs = ["first", "second", "third"].map((card) => ({
    ...base!,
    card,
    executions: [execution.id],
    live: false,
    parts: [],
  }));
  expect(taskLanes(runs, [], [], projections, new Set()).map((l) => [l.id, l.folded])).toEqual([
    ["first", true],
    ["second", true],
    ["third", false],
  ]);
});
