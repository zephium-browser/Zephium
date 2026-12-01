import { expect, it } from "vitest";
import type {
  WorkEnvironmentSnapshot,
  WorkRuntimeProjection,
  WorkExecutionStatus,
  TaskStatus,
  ResourceRecord_Serialize as Record,
} from "$shared/ipc/bindings";
import type { SessionTile } from "$domain/sessions";
import { orderTasks, projectTasks, summarize, taskInfo } from "../projection";
import { adopt } from "../adopt";
import { readFileSync } from "node:fs";
const legacy: WorkEnvironmentSnapshot = JSON.parse(
  readFileSync(
    new URL("../../../app/browser/tests/fixtures/legacy-desk.json", import.meta.url),
    "utf8",
  ),
);

const snapshot = {
  ...legacy,
  areas: [{ id: "area", title: "Fallback", task: "task" }],
  elements: [
    { id: "item", area: "area", reference: { kind: "objective", objective: "objective" } },
  ],
} as WorkEnvironmentSnapshot;
function row(
  status: TaskStatus,
  execution?: WorkExecutionStatus,
  tile?: SessionTile["state"],
  held = false,
) {
  const task = {
    id: "task",
    draft: { title: "Title", content: { kind: "task", status } },
    updated_at: String(Date.parse("2026-11-28T00:00:00Z") / 1000),
  } as Record;
  const run = summarize(
    {
      work: { id: "objective", objective: "Request", revision: "2" },
      executions: execution
        ? [{ id: "00000000010000000000000000", status: execution, spec: {}, artifacts: [] }]
        : [],
      interrupted: [],
    } as unknown as WorkRuntimeProjection,
    held,
    [],
  );
  return projectTasks(
    snapshot,
    new Map([["task", taskInfo(task)!]]),
    new Map([["objective", run]]),
    tile
      ? [
          {
            id: "s",
            area: "area",
            state: tile,
            updatedAt: 2,
            startedAt: 1,
            tail: [],
          } as unknown as SessionTile,
        ]
      : [],
    () => 0,
    new Map(),
  )[0]!;
}
it("projects personal status below live work, held pages, failures and session asks", () => {
  expect(row("open").state).toBe("todo");
  expect(row("active").state).toBe("todo");
  expect(row("blocked").state).toBe("waiting");
  expect(row("done").state).toBe("done");
  expect(row("done", "running").state).toBe("running");
  expect(row("done", "running", undefined, true).state).toBe("needs_you");
  expect(row("blocked", "failed")).toMatchObject({
    state: "needs_you",
    ask: { kind: "failed", objective: "objective" },
  });
  for (const state of ["starting", "working"] as const)
    expect(row("done", undefined, state).state).toBe("running");
  for (const state of ["needs_you", "failed"] as const)
    expect(row("done", "running", state).state).toBe("needs_you");
  expect(row("open", "completed")).toMatchObject({ state: "todo", finished: true });
});
it("orders all rows by personal attention, then recent activity within each section", () => {
  const done = row("done");
  const sorted = orderTasks([
    done,
    row("open"),
    row("blocked"),
    row("done", "running"),
    row("open", "failed"),
    { ...row("open"), activity: 1 },
    { ...done, activity: 1 },
  ]);
  expect(sorted.map((r) => r.state)).toEqual([
    "needs_you",
    "running",
    "waiting",
    "todo",
    "todo",
    "done",
    "done",
  ]);
  expect(sorted[3]!.activity).toBeGreaterThan(sorted[4]!.activity);
  expect(sorted[5]!.activity).toBeGreaterThan(sorted[6]!.activity);
});
it("adopts the legacy fixture once, preserving searches, run outputs, pins and used context", () => {
  const source = structuredClone(legacy) as WorkEnvironmentSnapshot;
  source.view.placements.find((p) => p.element === "schedule-plan")!.revision = 3;
  source.relations = [
    { id: "uses", from: "old-request", to: "first-table", kind: "uses", origin: { kind: "user" } },
  ];
  const plan = adopt(source, new Set(["first-note", "saved-search"]));
  expect(plan.remove).toEqual(["first-note"]);
  expect(plan.groups[0]?.elements).toEqual(["old-request", "first-table"]);
  expect(plan.groups[1]?.elements).toEqual([
    "schedule-request",
    "schedule-answer",
    "schedule-plan",
    "schedule-checklist",
    "old-follow-up-answer",
  ]);
  expect(plan.groups[2]?.objective).toBeNull();
  for (const [index, group] of plan.groups.entries())
    for (const e of source.elements) if (group.elements.includes(e.id)) e.area = String(index);
  source.elements = source.elements.filter((e) => !plan.remove.includes(e.id));
  expect(source.elements.filter((e) => !e.area).map((e) => e.id)).toEqual(["saved-search"]);
  expect(adopt(source)).toEqual({ groups: [], remove: [] });
});

it("keeps the first unanswered step and limits the row line to 80 Unicode characters", () => {
  const live = {
    id: "live",
    status: "running",
    spec: { request: "Review" },
    artifacts: [],
    steps: [
      {
        id: "answered",
        status: "running",
        kind: { kind: "ask", prompt: "Old", options: [], answer: "Yes" },
      },
      {
        id: "ask",
        status: "running",
        kind: { kind: "ask", prompt: "📑".repeat(90), options: ["A", "B"] },
      },
    ],
  };
  const p = {
    work: { id: "objective", objective: "Review", revision: "1" },
    executions: [live],
    interrupted: [],
  } as unknown as WorkRuntimeProjection;
  const run = summarize(p, false, []);
  expect(run.state).toBe("needs_you");
  expect([...run.line]).toHaveLength(80);
  expect(run.ask).toMatchObject({
    kind: "work",
    step: "ask",
    options: [
      { id: "A", tone: "primary" },
      { id: "B", tone: "neutral" },
    ],
  });
  const failed = summarize(
    {
      ...p,
      executions: [
        {
          ...p.executions[0]!,
          status: "failed",
          steps: [{ ...p.executions[0]!.steps![0]!, status: "failed", model_fault: "missing_key" }],
        },
      ],
    },
    false,
    [],
  );
  expect(failed.ask).toMatchObject({ kind: "failed", text: "The chosen model has no key." });
});
