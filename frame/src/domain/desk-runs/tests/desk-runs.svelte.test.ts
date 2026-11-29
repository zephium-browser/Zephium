import { afterEach, beforeEach, expect, it, vi } from "vitest";
import type {
  WorkEnvironmentSnapshot,
  WorkExecutionFact,
  WorkExecutionStatus,
  WorkHumanPageV1,
  WorkRuntimeProjection,
  WorkStepFact,
} from "$shared/ipc/bindings";
import { deskObjective } from "$domain/work-environment";
import { DeskRuns, type DeskRunsPort } from "../desk-runs.svelte";
import { deskRuns, runState, runTitle } from "../model";

const profile = "00000000000000000000000001";
const space = "space";
const desk = "desk";
const CROCKFORD = "0123456789ABCDEFGHJKMNPQRSTVWXYZ";
const ulid = (ms: number, tail = "0") => {
  let time = "";
  for (let rest = ms, i = 0; i < 10; i++, rest = Math.floor(rest / 32))
    time = CROCKFORD[rest % 32] + time;
  return `${time}${tail.padStart(16, "0")}`;
};
const LIMITS = {
  model_tokens: 100,
  cost_micro_usd: 0,
  operations: 1,
  timeout_seconds: 60,
  max_workers: 1,
};
const WORK = {
  flights: ulid(1_800_000_000_000, "1"),
  stays: ulid(1_800_000_100_000, "2"),
  dentist: ulid(1_800_000_200_000, "3"),
};

function execution(
  at: number,
  status: WorkExecutionStatus,
  extra: Partial<WorkExecutionFact> = {},
): WorkExecutionFact {
  return {
    id: ulid(at, "e"),
    approved_revision: "1",
    status,
    attempts: [],
    spec: {
      plan_revision: "1",
      limits: LIMITS,
      nodes: [{ node: "node", parent: null, capability: { kind: "synthesize" }, limits: LIMITS }],
      request: "flights to Lisbon in March under 300",
    },
    artifacts: [],
    user_artifacts: [],
    ...extra,
  } as WorkExecutionFact;
}

function projection(
  work: string,
  executions: WorkExecutionFact[],
  options: { revision?: string; objective?: string; interrupted?: string[] } = {},
): WorkRuntimeProjection {
  return {
    version: 1,
    executions,
    interrupted: options.interrupted ?? [],
    work: {
      schema_version: 2,
      id: work,
      profile,
      revision: options.revision ?? "1",
      lifecycle: "active",
      objective: options.objective ?? "Find flights",
      objective_revision: "1",
      context_revision: "1",
      objective_author: "user",
      status: "draft",
      plan: null,
      questions: [],
    },
  } as WorkRuntimeProjection;
}

function snapshot(objectives: string[], revision = "1"): WorkEnvironmentSnapshot {
  return {
    version: 1,
    id: desk,
    profile,
    space,
    title: "Lisbon",
    lifecycle: "active",
    revision,
    elements: objectives.map((objective, index) => ({
      id: `element-${index}`,
      reference: { kind: "objective", objective },
      area: null,
    })),
    areas: [],
    view: { revision: "1", x: 0, y: 0, zoom_milli: 1000, placements: [] },
  } as WorkEnvironmentSnapshot;
}

const ask = (answer: string | null): WorkStepFact =>
  ({
    id: "ask-1",
    turn: 1,
    status: answer ? "succeeded" : "running",
    kind: { kind: "ask", prompt: "Which dates?", options: ["Early", "Late"], answer },
  }) as WorkStepFact;

it("says where each run stands from its runtime facts alone", () => {
  const live = execution(1, "running");
  expect(runState(projection(WORK.flights, []))).toBe("idle");
  expect(runState(projection(WORK.flights, [live]))).toBe("working");
  expect(runState(projection(WORK.flights, [{ ...live, steps: [ask(null)] }]))).toBe("waiting");
  expect(runState(projection(WORK.flights, [{ ...live, steps: [ask("Early")] }]))).toBe("working");
  const held = [{ phase: "waiting_for_human" } as WorkHumanPageV1];
  expect(runState(projection(WORK.flights, [live]), held)).toBe("waiting");
  expect(runState(projection(WORK.flights, [execution(1, "completed")]))).toBe("done");
  expect(runState(projection(WORK.flights, [execution(1, "needs_review")]))).toBe("waiting");
  expect(runState(projection(WORK.flights, [execution(1, "cancelled")]))).toBe("stopped");
  expect(runState(projection(WORK.flights, [execution(1, "failed")]))).toBe("failed");
  // A run the last launch left behind is not still working.
  expect(runState(projection(WORK.flights, [live], { interrupted: [live.id] }))).toBe("failed");
});

it("names a run by its finish, else by the person's request, on one bounded line", () => {
  const asked = execution(1, "running");
  expect(runTitle(projection(WORK.flights, [asked]))).toBe("flights to Lisbon in March under 300");
  const named = execution(2, "completed", { title: "Lisbon flights" });
  expect(runTitle(projection(WORK.flights, [asked, named]))).toBe("Lisbon flights");
  expect(
    runTitle(
      projection(WORK.flights, [], {
        objective: `  Find\n${String.fromCharCode(0x202e)}dentist  `,
      }),
    ),
  ).toBe("Find dentist");
  const long = runTitle(projection(WORK.flights, [], { objective: "a".repeat(400) }));
  expect(Array.from(long)).toHaveLength(120);
});

it("lists the most recently started run first and skips requests not read yet", () => {
  const projections = new Map([
    [WORK.flights, projection(WORK.flights, [execution(1_800_000_900_000, "completed")])],
    [WORK.stays, projection(WORK.stays, [execution(1_800_000_500_000, "running")])],
  ]);
  const rows = deskRuns([WORK.flights, WORK.stays, WORK.dentist], projections);
  expect(rows.map((row) => [row.objective, row.state])).toEqual([
    [WORK.flights, "done"],
    [WORK.stays, "working"],
  ]);
});

let runs: DeskRuns;
let native: {
  desk: ReturnType<typeof vi.fn<DeskRunsPort["desk"]>>;
  work: ReturnType<typeof vi.fn<DeskRunsPort["work"]>>;
  held: ReturnType<typeof vi.fn<DeskRunsPort["held"]>>;
  on: Parameters<DeskRunsPort["watch"]>[1] | null;
  stop: ReturnType<typeof vi.fn<() => void>>;
};
const facts = new Map<string, WorkRuntimeProjection>();
let shown = snapshot([]);

beforeEach(() => {
  vi.useFakeTimers();
  facts.clear();
  shown = snapshot([WORK.flights, WORK.stays]);
  facts.set(WORK.flights, projection(WORK.flights, [execution(1_800_000_000_000, "completed")]));
  facts.set(WORK.stays, projection(WORK.stays, [execution(1_800_000_100_000, "running")]));
  native = {
    desk: vi.fn(async () => shown),
    work: vi.fn(async (_profile: string, work: string) => facts.get(work) ?? null),
    held: vi.fn(async () => []),
    on: null,
    stop: vi.fn<() => void>(),
  };
  runs = new DeskRuns();
  runs.connect({
    desk: native.desk,
    work: native.work,
    held: native.held,
    watch: async (_profile, on) => {
      native.on = on;
      return native.stop;
    },
  });
});
afterEach(() => {
  runs.follow(null);
  vi.useRealTimers();
});

it("reads the desk in front and each of its requests, then shows them as rows", async () => {
  runs.follow({ profile, space, desk });
  await vi.runAllTimersAsync();
  expect(native.desk).toHaveBeenCalledWith(profile, desk);
  expect(runs.rows.map((row) => [row.objective, row.state])).toEqual([
    [WORK.stays, "working"],
    [WORK.flights, "done"],
  ]);
  // Only a live run is asked about pages held for a person.
  expect(native.held).toHaveBeenCalledExactlyOnceWith(profile, WORK.stays);
});

it("paces a live run's many changes and follows a new request onto the desk", async () => {
  runs.follow({ profile, space, desk });
  await vi.runAllTimersAsync();
  native.work.mockClear();
  facts.set(
    WORK.stays,
    projection(WORK.stays, [execution(1_800_000_100_000, "completed")], { revision: "2" }),
  );
  for (let i = 0; i < 5; i++) native.on!.work(WORK.stays);
  native.on!.work("someone-elses-work");
  await vi.runAllTimersAsync();
  expect(native.work).toHaveBeenCalledExactlyOnceWith(profile, WORK.stays);
  expect(runs.rows.find((row) => row.objective === WORK.stays)?.state).toBe("done");

  shown = snapshot([WORK.flights, WORK.stays, WORK.dentist], "2");
  facts.set(WORK.dentist, projection(WORK.dentist, [execution(1_800_000_300_000, "running")]));
  native.on!.desk("another-desk");
  await vi.runAllTimersAsync();
  expect(runs.rows).toHaveLength(2);
  native.on!.desk(desk);
  await vi.runAllTimersAsync();
  expect(runs.rows[0]?.objective).toBe(WORK.dentist);
});

it("refuses another profile's, space's or desk's facts and older snapshots", async () => {
  shown = { ...snapshot([WORK.flights]), space: "elsewhere" } as WorkEnvironmentSnapshot;
  runs.follow({ profile, space, desk });
  await vi.runAllTimersAsync();
  expect(runs.rows).toEqual([]);

  shown = snapshot([WORK.flights], "5");
  facts.set(WORK.flights, {
    ...projection(WORK.flights, []),
    work: { ...projection(WORK.flights, []).work, profile: "intruder" },
  });
  runs.refresh();
  await vi.runAllTimersAsync();
  expect(runs.objectives).toEqual([WORK.flights]);
  expect(runs.rows).toEqual([]);

  shown = snapshot([WORK.flights, WORK.stays], "4");
  runs.refresh();
  await vi.runAllTimersAsync();
  expect(runs.objectives).toEqual([WORK.flights]);
});

it("forgets a desk it leaves and ignores answers that arrive after", async () => {
  let release!: (value: WorkEnvironmentSnapshot) => void;
  native.desk.mockImplementationOnce(() => new Promise((resolve) => (release = resolve)));
  runs.follow({ profile, space, desk });
  await vi.advanceTimersByTimeAsync(0);
  runs.follow({ profile, space, desk: "other" });
  expect(native.stop).toHaveBeenCalledOnce();
  release(snapshot([WORK.flights]));
  await vi.runAllTimersAsync();
  expect(runs.objectives).toEqual([]);
  expect(runs.scope?.desk).toBe("other");
});

it("asks the canvas to show a request, and lets go of it for a new agent", async () => {
  runs.follow({ profile, space, desk });
  await vi.runAllTimersAsync();
  expect(await runs.open("not-on-this-desk")).toBe(false);
  expect(deskObjective.current(profile, space, desk)).toBeNull();
  expect(await runs.open(WORK.stays)).toBe(true);
  expect(deskObjective.current(profile, space, desk)?.objective).toBe(WORK.stays);
  const before = deskObjective.released(profile, space, desk);
  await runs.release();
  expect(deskObjective.current(profile, space, desk)).toBeNull();
  expect(deskObjective.released(profile, space, desk)).toBeGreaterThan(before);
  expect(deskObjective.released(profile, space, "other")).toBe(0);
});

it("asks a busy request again a few times, then waits for its next change", async () => {
  native.work.mockImplementation(async (_profile, work) =>
    work === WORK.stays ? null : (facts.get(work) ?? null),
  );
  runs.follow({ profile, space, desk });
  await vi.runAllTimersAsync();
  expect(native.work.mock.calls.filter(([, work]) => work === WORK.stays)).toHaveLength(4);
  expect(runs.rows.map((row) => row.objective)).toEqual([WORK.flights]);
  native.work.mockImplementation(async (_profile, work) => facts.get(work) ?? null);
  native.on!.work(WORK.stays);
  await vi.runAllTimersAsync();
  expect(runs.rows.map((row) => row.objective)).toEqual([WORK.stays, WORK.flights]);
});
