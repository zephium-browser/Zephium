import { expect, test } from "vitest";
import type { WorkEnvironmentSnapshot, WorkRuntimeProjection } from "$shared/ipc/bindings";
import { environmentStages } from "../lib/project-environment-board";
import { environmentRequests } from "../lib/project-environment-thread";
import { deskRuns } from "../lib/run/fold";
import { projection, snapshot } from "./environment-fixtures";

/** A ULID asked `minutes` after the hour the desk was drawn in. */
const DRAWN = Date.UTC(2026, 11, 5, 9);
const CROCKFORD = "0123456789ABCDEFGHJKMNPQRSTVWXYZ";
function ulid(minutes: number) {
  let time = DRAWN + minutes * 60_000;
  let head = "";
  for (let index = 0; index < 10; index++) {
    head = CROCKFORD[time % 32] + head;
    time = Math.floor(time / 32);
  }
  return `${head}${"0".repeat(16)}`;
}
const [A, B, C] = [ulid(-20), ulid(-10), ulid(5)];

/** Three requests on one work, the last asked after the desk was drawn. */
function thread(status: WorkRuntimeProjection["executions"][number]["status"] = "completed") {
  const state = structuredClone(projection);
  const first = state.executions[0]!;
  first.id = A;
  first.spec.request = "Compare quiet keyboards";
  state.executions = ["Show me the quietest one", "And the wireless ones"].reduce(
    (executions, request, index) => {
      const next = structuredClone(first);
      next.id = [B, C][index]!;
      next.spec.request = request;
      return [...executions, next];
    },
    [first],
  );
  state.executions.at(-1)!.status = status;
  const scene: WorkEnvironmentSnapshot = {
    ...snapshot,
    elements: snapshot.elements.map((element) =>
      "execution" in element.reference && element.reference.execution === "execution"
        ? { ...element, reference: { ...element.reference, execution: A } }
        : element,
    ),
    view: {
      ...snapshot.view,
      placements: [{ element: "objective-card", x: 0, y: 0, width: 320, height: 150 }],
    },
  };
  return { scene, objectives: new Map([["objective", state]]) };
}

const SECOND = `request:objective-card:${B}`;
const LAST = `request:objective-card:${C}`;

test("a desk lists every request of its works as a run, oldest first, by when it was asked", () => {
  const { scene, objectives } = thread();
  const runs = deskRuns(scene, objectives);
  expect(runs.map((run) => run.card)).toEqual(["objective-card", SECOND, LAST]);
  expect(runs.map((run) => run.request)).toEqual([
    "Compare quiet keyboards",
    "Show me the quietest one",
    "And the wireless ones",
  ]);
  expect(runs[0]!.at).toBeLessThan(runs[1]!.at);
  expect(runs.every((run) => run.work === "objective" && !run.live)).toBe(true);
  // The one still running says so; the others stay settled.
  const running = thread("running");
  expect(deskRuns(running.scene, running.objectives).map((run) => run.live)).toEqual([
    false,
    false,
    true,
  ]);
});

test("runs whose ids tell no time keep the order they were asked in", () => {
  const { scene, objectives } = thread();
  const state = objectives.get("objective")!;
  for (const [index, run] of state.executions.entries()) run.id = `run-${index}`;
  expect(deskRuns(scene, objectives).map((run) => run.card)).toEqual([
    "objective-card",
    "request:objective-card:run-1",
    "request:objective-card:run-2",
  ]);
});

test("a desk's flow draws only its open request, from where the flow starts it", () => {
  const { scene, objectives } = thread();
  const at = { x: 400, y: 1200 };
  const stages = environmentStages(scene, objectives, { flow: { card: SECOND, at } });
  expect(stages.map((stage) => stage.card)).toEqual([SECOND]);
  expect(stages[0]!.place).toMatchObject(at);
  // The follow-up drawn alone still has its own request card.
  expect(environmentRequests(stages).items.map((item) => item.id)).toEqual([SECOND]);
  // A search open draws no request at all.
  expect(environmentStages(scene, objectives, { flow: { card: null, at } })).toEqual([]);
});

test("a malformed desk with no works lists no runs", () => {
  const { scene } = thread();
  expect(deskRuns(scene, new Map())).toEqual([]);
});
