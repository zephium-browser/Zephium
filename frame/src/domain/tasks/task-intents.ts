import { SvelteMap } from "svelte/reactivity";
import { settle } from "$domain/operations";
import type {
  MakeTasksSource,
  ProjectDraft,
  ProjectField,
  Reminder,
  Repeat,
  ResourceId,
  SpaceId,
  TaskAgent,
  TaskField_Deserialize as TaskField,
  TaskOwner_Serialize as TaskOwner,
  TaskPriority,
  TaskState_Serialize as TaskState,
  TaskStep,
} from "$shared/ipc/bindings";
import type { ResourceDraft, ResourceIntent } from "$shared/ipc/resource-wire";
import { submit, type Refusal, type Written } from "./transport";

export type { TaskField };

/** Deferred work (closing a running task, starting an agent) settles on native's ledger. */
const DEFERRED_WAIT_MS = 30_000;

/** Typed field writes. The interface calls `description` the notes. */
export const field = {
  title: (value: string): TaskField => ({ field: "title", value }),
  notes: (value: string): TaskField => ({ field: "description", value }),
  state: (value: TaskState): TaskField => ({ field: "status", value }),
  schedule: (date: string | null, time: string | null = null): TaskField => ({
    field: "schedule",
    date,
    time: date === null ? null : time,
  }),
  deadline: (date: string | null): TaskField => ({ field: "deadline", date }),
  duration: (minutes: number | null): TaskField => ({ field: "duration", minutes }),
  home: (area: SpaceId | null, project: ResourceId | null = null): TaskField => ({
    field: "home",
    area,
    project: area === null ? null : project,
  }),
  owner: (owner: TaskOwner, agent: TaskAgent | null = null): TaskField => ({
    field: "owner",
    owner,
    agent: owner === "you" ? null : agent,
  }),
  next: (text: string | null): TaskField => ({ field: "next", text }),
  repeat: (value: Repeat | null): TaskField => ({ field: "repeat", value }),
  reminders: (value: Reminder[]): TaskField => ({ field: "reminders", value }),
  priority: (value: TaskPriority): TaskField => ({ field: "priority", value }),
  steps: (value: TaskStep[]): TaskField => ({ field: "steps", value }),
  pinned: (value: boolean): TaskField => ({ field: "pinned", value }),
  position: (sortKey: string | null): TaskField => ({ field: "position", sort_key: sortKey }),
};

/** What a write settled as. `pending` is admitted work native has not finished: only its
 *  projection says when it has. */
export type Outcome =
  | Exclude<Written, { kind: "deferred" } | { kind: "refused" }>
  | { kind: "settled" }
  | { kind: "pending"; operation: string }
  | { kind: "refused"; error: Refusal };

/** Joins a deferred admission to the operation ledger. */
async function settled(written: Written): Promise<Outcome> {
  if (written.kind !== "deferred") return written;
  const result = await settle(
    Promise.resolve({ operation_id: written.operation, accepted: true }),
    DEFERRED_WAIT_MS,
  );
  if (result.outcome !== "failed") {
    if (result.outcome === "rejected") return { kind: "refused", error: "conflict" };
    return result.outcome === "deferred"
      ? { kind: "pending", operation: written.operation }
      : { kind: "settled" };
  }
  return result.reason === "timeout" || result.reason === "unresolved"
    ? { kind: "pending", operation: written.operation }
    : { kind: "refused", error: "outcome_unknown" };
}

export function write(profile: string, intent: ResourceIntent): Promise<Outcome> {
  return submit(profile, intent).then(settled);
}

export const intent = {
  update: (id: string, set: TaskField[], expect: TaskField[] = []): ResourceIntent => ({
    kind: "update_task",
    id,
    set,
    expect,
  }),
  complete: (id: string, expectRevision: string | null = null): ResourceIntent => ({
    kind: "complete_task",
    id,
    expect_revision: expectRevision,
  }),
  create: (draft: ResourceDraft): ResourceIntent => ({ kind: "create", draft }),
  createMany: (drafts: ResourceDraft[], source: MakeTasksSource): ResourceIntent => ({
    kind: "create_tasks",
    drafts,
    source,
  }),
  trash: (id: string, revision: string): ResourceIntent => ({
    kind: "trash",
    id,
    expected_revision: revision,
  }),
  restore: (id: string, revision: string): ResourceIntent => ({
    kind: "restore",
    id,
    expected_revision: revision,
  }),
  comment: (task: string, text: string): ResourceIntent => ({ kind: "comment", task, text }),
  link: (task: string, url: string, title: string | null = null): ResourceIntent => ({
    kind: "link",
    task,
    url,
    title,
  }),
  unlink: (task: string, link: string): ResourceIntent => ({ kind: "unlink", task, link }),
  promoteStep: (task: string, step: string): ResourceIntent => ({
    kind: "promote_step",
    task,
    step,
  }),
  startAgent: (task: string): ResourceIntent => ({ kind: "start_agent", task }),
  stopAgent: (task: string): ResourceIntent => ({ kind: "stop_agent", task }),
  createProject: (draft: ProjectDraft): ResourceIntent => ({ kind: "create_project", draft }),
  updateProject: (id: string, revision: string, set: ProjectField[]): ResourceIntent => ({
    kind: "update_project",
    id,
    expected_revision: revision,
    set,
  }),
  trashProject: (id: string, revision: string): ResourceIntent => ({
    kind: "trash_project",
    id,
    expected_revision: revision,
  }),
  restoreProject: (id: string, revision: string): ResourceIntent => ({
    kind: "restore_project",
    id,
    expected_revision: revision,
  }),
};

type Failure = { fields: readonly TaskField["field"][]; error: Refusal };
/** Writes that name no field (a comment, a link, starting an agent) hold the whole task. */
const WHOLE = "*";

/**
 * A profile's task writes and what is still on its way. Nothing here claims a write
 * landed: a field is pending until native answers, and a refusal is kept for the
 * surface to say so and offer the write again.
 */
export class TaskWrites {
  readonly #pending = new SvelteMap<string, ReadonlyMap<string, number>>();
  readonly #failed = new SvelteMap<string, Failure>();

  constructor(readonly profile: string) {}

  /** Whether a write to this task (or this field of it) is waiting on native. */
  pending(task: string, name?: TaskField["field"]): boolean {
    const fields = this.#pending.get(task);
    return !!fields && (name === undefined || fields.has(name));
  }

  failure(task: string): Failure | null {
    return this.#failed.get(task) ?? null;
  }

  dismiss(task: string) {
    this.#failed.delete(task);
  }

  update(task: string, set: TaskField[], expect: TaskField[] = []): Promise<Outcome> {
    return this.#track(
      task,
      set.map((one) => one.field),
      intent.update(task, set, expect),
    );
  }

  /** The one path that rolls a repeat forward and stops a running agent. */
  complete(task: string, revision: string | null = null): Promise<Outcome> {
    return this.#track(task, ["status"], intent.complete(task, revision));
  }

  run(task: string, request: ResourceIntent): Promise<Outcome> {
    return this.#track(task, [], request);
  }

  #hold(task: string, marks: readonly string[], step: 1 | -1) {
    const held = new Map(this.#pending.get(task));
    for (const name of marks) {
      const left = (held.get(name) ?? 0) + step;
      if (left > 0) held.set(name, left);
      else held.delete(name);
    }
    if (held.size) this.#pending.set(task, held);
    else this.#pending.delete(task);
  }

  async #track(
    task: string,
    fields: readonly TaskField["field"][],
    request: ResourceIntent,
  ): Promise<Outcome> {
    const marks = fields.length ? fields : [WHOLE];
    this.#hold(task, marks, 1);
    this.#failed.delete(task);
    const outcome = await write(this.profile, request);
    this.#hold(task, marks, -1);
    if (outcome.kind === "refused") this.#failed.set(task, { fields, error: outcome.error });
    return outcome;
  }
}
