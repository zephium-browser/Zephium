import { expect, test } from "vitest";
import { createRawSnippet } from "svelte";
import { overlaps, type CanvasSearchGroup, type Rect } from "$shared/canvas";
import { environmentRequests } from "../lib/project-environment-thread";
import { environmentStages } from "../lib/project-environment-board";
import { environmentItems, environmentView, viewPlacements } from "../lib/project-environment";
import { deskView, searchGroupId } from "../lib/project-desk-view";
import { projection, snapshot } from "./environment-fixtures";
import type { WorkEnvironmentSnapshot, WorkRuntimeProjection } from "$shared/ipc/bindings";

function searchGroup(box: Rect): CanvasSearchGroup {
  return {
    id: searchGroupId("search"),
    box,
    head: box,
    label: "Search",
    stops: [],
    draggable: true,
    draw: createRawSnippet<[string]>(() => ({ render: () => "<div></div>" })),
    place: async () => true,
    tidy: async () => true,
  };
}

/** Three messages on one work: the first one, then two continuations. */
function thread(): {
  snapshot: WorkEnvironmentSnapshot;
  objectives: Map<string, WorkRuntimeProjection>;
} {
  const state = structuredClone(projection);
  const first = state.executions[0]!;
  first.spec.request = "Compare quiet keyboards";
  state.executions = ["Show me the quietest one", "And the wireless ones"].reduce(
    (executions, request, index) => {
      const next = structuredClone(first);
      next.id = `continuation-${index + 1}`;
      next.spec.request = request;
      return [...executions, next];
    },
    [first],
  );
  state.work.objective = "And the wireless ones";
  return {
    snapshot: {
      ...snapshot,
      view: {
        ...snapshot.view,
        placements: [
          { element: "objective-card", x: 0, y: 0, width: 320, height: 150 },
          { element: "result-card", x: 800, y: 300, width: 420, height: 360 },
        ],
      },
    },
    objectives: new Map([["objective", state]]),
  };
}

test("every message keeps its own request card, one run each down the request column", () => {
  const { snapshot: scene, objectives } = thread();
  const stages = environmentStages(scene, objectives);
  // The first lane's board holds the result beside the column; a saved absolute place is ignored.
  const first = stages[0]!;
  expect(first.board.blocks.map((block) => [block.id, block.kind])).toEqual([
    ["result-card", "document"],
  ]);
  expect(first.lane.rects["result-card"]).toMatchObject({
    x: Math.ceil((first.lane.requestEnd + 96) / 8) * 8,
  });
  const below = first.lane.extent + 120;
  expect(stages.map((stage) => [stage.card, stage.request, stage.place.x, stage.place.y])).toEqual([
    ["objective-card", "Compare quiet keyboards", 0, 0],
    ["request:objective-card:continuation-1", "Show me the quietest one", 0, below],
    // A lane with nothing but its request is as tall as the request: 80 px, its floor.
    ["request:objective-card:continuation-2", "And the wireless ones", 0, below + 80 + 120],
  ]);
  // The request card the work began with keeps the first sentence, not the last.
  expect(environmentItems(scene, [], [], objectives)[0]?.title).toBe("Compare quiet keyboards");
  const requests = environmentRequests(stages);
  expect(requests.items.map((item) => [item.id, item.type, item.title])).toEqual([
    ["request:objective-card:continuation-1", "request", "Show me the quietest one"],
    ["request:objective-card:continuation-2", "request", "And the wireless ones"],
  ]);
  // The thread joins request to request down the column; each band's own lines run across it.
  expect(
    requests.links
      .filter((link) => link.kind === "thread")
      .map((link) => [link.kind, link.source, link.target]),
  ).toEqual([
    ["thread", "objective-card", "request:objective-card:continuation-1"],
    ["thread", "request:objective-card:continuation-1", "request:objective-card:continuation-2"],
  ]);
  expect(requests.positions).toMatchObject({
    "objective-card": { x: 0, y: 0 },
    "request:objective-card:continuation-1": { x: 0, y: below },
  });
});

test("running the same sentence again continues the stage it began", () => {
  const { snapshot: scene, objectives } = thread();
  const state = objectives.get("objective")!;
  state.executions = state.executions.slice(0, 1);
  const again = structuredClone(state.executions[0]!);
  again.id = "retry";
  state.executions = [state.executions[0]!, again];
  const stages = environmentStages(scene, objectives);
  expect(stages).toHaveLength(1);
  expect(stages[0]!.executions).toEqual(["execution", "retry"]);
});

test("desk repair lays the run clear of search and saves the repaired footprints", () => {
  const run = structuredClone(projection);
  const execution = run.executions[0]!;
  const answerElement = {
    id: "answer-card",
    area: null,
    reference: {
      kind: "artifact" as const,
      objective: run.work.id,
      execution: execution.id,
      artifact: "answer",
    },
  };
  execution.artifacts.push({
    ...execution.artifacts[0]!,
    id: "answer",
    data: { kind: "reply", headline: "Done", text: "", points: [], figures: [] },
  });
  const search = { x: 400, y: 0, width: 400, height: 300 };
  const group = searchGroup(search);
  const scene: WorkEnvironmentSnapshot = {
    ...snapshot,
    elements: [
      ...snapshot.elements,
      answerElement,
      { id: "search-card", area: null, reference: { kind: "search", search: "search" } },
    ],
    view: {
      ...snapshot.view,
      placements: [
        { element: "objective-card", x: 0, y: 0, width: 320, height: 80 },
        { element: "result-card", x: 0, y: 0, width: 1564, height: 461 },
        { element: "answer-card", x: 0, y: 0, width: 420, height: 300 },
        { element: "search-card", ...search },
      ],
    },
  };
  const objectives = new Map([[run.work.id, run]]);
  function arrange(current: WorkEnvironmentSnapshot) {
    const items = environmentItems(current, [], [], objectives);
    const own = deskView(current, environmentView(current), items, [group], undefined);
    const stages = environmentStages(current, objectives, {
      around: { [group.id]: { ...search, ...own.positions[group.id] } },
      deskPositions: own.positions,
    });
    const rects = stages[0]!.lane.rects;
    expect(Object.values(rects).every((rect) => !overlaps(rect, search))).toBe(true);
    return viewPlacements(
      current,
      { ...own, positions: { ...own.positions, ...rects }, sizes: { ...own.sizes, ...rects } },
      stages,
      undefined,
      [group],
    );
  }
  const placements = arrange(scene);
  expect(placements).toHaveLength(scene.elements.length);
  for (const [index, rect] of placements.entries())
    expect(placements.slice(0, index).filter((other) => overlaps(rect, other))).toEqual([]);
  expect(arrange({ ...scene, view: { ...scene.view, placements } })).toEqual(placements);
});

test.each(["before", "after"])(
  "a request and its answer clear a search as one shape when its projection arrives %s the first checkpoint",
  (arrival) => {
    const request = { x: 1728, y: 1400, width: 320, height: 80 };
    const group = searchGroup({ x: 2080, y: 1400, width: 440, height: 160 });
    const scene: WorkEnvironmentSnapshot = {
      ...snapshot,
      elements: [
        ...snapshot.elements,
        { id: "search-card", area: null, reference: { kind: "search", search: "search" } },
      ],
    };
    const settled = structuredClone(projection);
    const execution = settled.executions[0]!;
    execution.user_artifacts = [];
    execution.artifacts[0]!.data = {
      kind: "reply",
      headline: "Done",
      text: "",
      points: [],
      figures: [],
    };
    const ready = new Map([[settled.work.id, settled]]);
    const pending = new Map<string, WorkRuntimeProjection>();

    function arrange(
      current: WorkEnvironmentSnapshot,
      objectives: ReadonlyMap<string, WorkRuntimeProjection>,
      requested?: { id: string; at: Rect },
    ) {
      const own = deskView(
        current,
        environmentView(current),
        environmentItems(current, [], [], objectives),
        [group],
        requested,
      );
      const stages = environmentStages(current, objectives, {
        around: { [group.id]: group.box, "objective-card": request },
        deskPositions: own.positions,
      });
      const rects = stages[0]?.lane.rects ?? {};
      const at =
        environmentRequests(stages).positions["objective-card"] ?? own.positions["objective-card"]!;
      expect(at.x).toBe(request.x);
      if (objectives.size) {
        const asked = rects["objective-card"]!;
        expect(rects["result-card"]?.x).toBeGreaterThan(asked.x + asked.width);
        expect(Math.abs(rects["result-card"]!.y - asked.y)).toBeLessThan(asked.height);
        for (const rect of Object.values(rects)) expect(overlaps(rect, group.box)).toBe(false);
      }
      const placements = viewPlacements(
        current,
        { ...own, positions: { ...own.positions, ...rects }, sizes: { ...own.sizes, ...rects } },
        stages,
        undefined,
        [group],
      );
      expect(placements.find(({ element }) => element === "objective-card")).toMatchObject(at);
      return { ...current, view: { ...current.view, placements } };
    }

    const first = arrange(scene, arrival === "before" ? ready : pending, {
      id: "objective-card",
      at: request,
    });
    const saved = arrange(first, ready);
    expect(arrange(saved, ready).view.placements).toEqual(saved.view.placements);
  },
);
