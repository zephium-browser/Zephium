import { expect, test } from "vitest";
import type { WorkEnvironmentSnapshot, WorkRuntimeProjection } from "$shared/ipc/bindings";
import { environmentStages } from "../lib/project-environment-board";
import { environmentBoards } from "../lib/project-environment";
import { requestDress } from "../lib/project-environment-thread";
import { deskFolds } from "../lib/run/fold";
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

test("a desk folds every finished run but the newest, unless opened again", () => {
  const { scene, objectives } = thread();
  expect([...deskFolds(scene, objectives)]).toEqual(["objective-card", SECOND]);
  expect([...deskFolds(scene, objectives, new Set(["objective-card"]))]).toEqual([SECOND]);
  // The newest request still running folds the ones under it and stays open itself.
  const running = thread("running");
  expect([...deskFolds(running.scene, running.objectives)]).toEqual(["objective-card", SECOND]);
});

test("runs whose ids tell no time fold in the order they were asked", () => {
  const { scene, objectives } = thread();
  const state = objectives.get("objective")!;
  for (const [index, run] of state.executions.entries()) run.id = `run-${index}`;
  const plain: WorkEnvironmentSnapshot = {
    ...scene,
    elements: scene.elements.map((element) =>
      "execution" in element.reference && element.reference.execution === A
        ? { ...element, reference: { ...element.reference, execution: "run-0" } }
        : element,
    ),
  };
  expect([...deskFolds(plain, objectives)]).toEqual([
    "objective-card",
    "request:objective-card:run-1",
  ]);
});

test("a folded request keeps only its light form, and opening it draws the run again", () => {
  const { scene, objectives } = thread();
  const open = environmentStages(scene, objectives);
  const folded = environmentStages(scene, objectives, { folded: new Set(["objective-card"]) });
  const [whole, light] = [open[0]!, folded[0]!];
  expect(whole.light).toBeUndefined();
  expect(Object.keys(whole.lane.rects).length).toBeGreaterThan(1);
  expect(light.light).toMatchObject({ request: "Compare quiet keyboards", settled: true });
  expect(Object.keys(light.lane.rects)).toEqual(["objective-card"]);
  expect([light.objects, light.parts, light.inputs, light.board.blocks]).toEqual([[], [], [], []]);
  expect(light.reply).toBeUndefined();
  expect(light.sources).toBeUndefined();
  // Nothing of the run is drawn, and its request carries the light form.
  expect(environmentBoards(folded).filter((item) => item.id.startsWith("result"))).toEqual([]);
  expect(requestDress(folded).get("objective-card")?.light).toBe(light.light);
  // The folded lane is shorter, so the requests under it rise.
  expect(folded[1]!.place.y).toBeLessThan(open[1]!.place.y);
});

test("a request whose run still goes never folds, whatever it is asked", () => {
  const { scene, objectives } = thread("running");
  const stages = environmentStages(scene, objectives, { folded: new Set([LAST]) });
  expect(stages.at(-1)!.light).toBeUndefined();
});
