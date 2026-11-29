import type {
  WorkEnvironmentSnapshot,
  WorkExecutionFact,
  WorkHumanPageV1,
  WorkRuntimeProjection,
} from "$shared/ipc/bindings";

export type DeskRunState = "idle" | "working" | "waiting" | "done" | "stopped" | "failed";

export type DeskRun = {
  objective: string;
  title: string;
  state: DeskRunState;
  /** When the run last started something, Unix epoch milliseconds; 0 when unknown. */
  at: number;
};

export const MAX_RUNS = 32;
const TITLE = 120;
const LIVE: ReadonlySet<string> = new Set(["approved", "running", "cancel_requested"]);
const ULID = "0123456789ABCDEFGHJKMNPQRSTVWXYZ";
const HIDDEN = /[\p{Cc}\u061c\u200e\u200f\u202a-\u202e\u2066-\u2069]/gu;

/** The desk's agent requests, newest last, at most the newest 32. */
export function deskObjectives(snapshot: WorkEnvironmentSnapshot): string[] {
  const seen = new Set<string>();
  for (const element of snapshot.elements)
    if (element.reference.kind === "objective") seen.add(element.reference.objective);
  return [...seen].slice(-MAX_RUNS);
}

function ulidMs(id: string): number {
  if (id.length < 10) return 0;
  let ms = 0;
  for (const char of id.slice(0, 10).toUpperCase()) {
    const digit = ULID.indexOf(char);
    if (digit < 0) return 0;
    ms = ms * 32 + digit;
  }
  return Number.isSafeInteger(ms) ? ms : 0;
}

function line(text: string): string {
  const flat = text.replace(HIDDEN, " ").replace(/\s+/gu, " ").trim();
  const chars = Array.from(flat);
  return chars.length > TITLE ? `${chars.slice(0, TITLE - 1).join("")}…` : flat;
}

function asking(execution: WorkExecutionFact): boolean {
  return (execution.steps ?? []).some(
    (step) =>
      step.status === "running" &&
      ((step.kind.kind === "ask" && !step.kind.answer) ||
        (step.kind.kind === "confirm" && !step.kind.confirm.decision)),
  );
}

export function runState(
  projection: WorkRuntimeProjection,
  held: readonly WorkHumanPageV1[] = [],
): DeskRunState {
  const live = projection.executions.filter(
    (execution) => LIVE.has(execution.status) && !projection.interrupted.includes(execution.id),
  );
  if (live.length)
    return live.some(asking) || held.some((page) => page.phase === "waiting_for_human")
      ? "waiting"
      : "working";
  if (projection.work.status === "needs_input") return "waiting";
  const last = projection.executions.at(-1);
  if (!last) return "idle";
  if (last.status === "needs_review") return "waiting";
  if (last.status === "completed") return "done";
  if (last.status === "cancelled") return "stopped";
  return "failed";
}

export function runTitle(projection: WorkRuntimeProjection): string {
  const named = projection.executions.findLast((execution) => execution.title?.trim())?.title;
  const asked = projection.executions[0]?.spec.request?.trim();
  return line(named || asked || projection.work.objective);
}

/** One row per agent request on the desk, the most recently started first. */
export function deskRuns(
  objectives: readonly string[],
  projections: ReadonlyMap<string, WorkRuntimeProjection>,
  held: ReadonlyMap<string, readonly WorkHumanPageV1[]> = new Map(),
): DeskRun[] {
  return objectives
    .flatMap((objective, order) => {
      const projection = projections.get(objective);
      if (!projection) return [];
      const title = runTitle(projection);
      if (!title) return [];
      const latest = projection.executions.at(-1)?.id;
      const run: DeskRun = {
        objective,
        title,
        state: runState(projection, held.get(objective)),
        at: (latest ? ulidMs(latest) : 0) || ulidMs(objective),
      };
      return [{ run, order }];
    })
    .sort((a, b) => b.run.at - a.run.at || b.order - a.order)
    .map(({ run }) => run);
}
