import { SvelteDate, SvelteMap, SvelteSet } from "svelte/reactivity";
import { registerCloseTask } from "$shared/lib/close";
import { events } from "$shared/ipc/native-events";
import type {
  ProjectSummary_Serialize as ProjectSummary,
  ResourceRecord_Serialize as ResourceRecord,
  TaskContext,
  TaskCounts,
  TaskField_Deserialize as TaskField,
  TaskOwner_Serialize as TaskOwner,
  TaskPriority,
  TaskQuery,
  TaskRow_Serialize as ListedRow,
  TaskState_Serialize as TaskState,
  TaskStep,
} from "$shared/ipc/bindings";
import type { ResourceDraft, ResourceIntent } from "$shared/ipc/resource-wire";
import { readOverview, readPage, readRecord, submit, type Written } from "./transport";
import { intent } from "./task-intents";
import { settle } from "$domain/operations";
import { watchSystem } from "./system";

/*
 * The session the current Tasks tool, its page and Work's task rail are drawn from, on
 * the stage 3 contracts. The redesigned tool reads `TaskViewSession` and writes through
 * `TaskWrites`; this one keeps the drafted, undoable editing the current surfaces rely on
 * until they are replaced.
 */

const PAGE_SIZE = 100;
const MAX_LISTED = 1000;
const SEARCH_DEBOUNCE_MS = 180;
const REFRESH_DEBOUNCE_MS = 100;
/** A pause long enough to be the end of a thought rather than of a word.
 *  Leaving the field, the task or the window saves at once, so closing
 *  mid-sentence never waits on it. */
const TEXT_DEBOUNCE_MS = 1000;
const UNDO_DEPTH = 16;
const DEFERRED_WAIT_MS = 30_000;
/** The fields whose change can move a task between views, lists or counts. */
const COUNTED = new Set<TaskField["field"]>(["status", "schedule", "deadline", "home"]);
/** A row drawn for a task native has not created yet. It has no id to act on. */
const PLACEHOLDER = "pending:";

/** The views the current tool offers, read through Rust's sections. */
type TaskView = "inbox" | "today" | "upcoming" | "all" | "completed";
/** Where a task came from, as a row draws it. */
type TaskOriginKind = "you" | "agent" | "github" | "capture";

/** A project as the current tool lists it. */
export type TaskList = {
  id: string;
  area: string;
  title: string;
  revision: string;
  /** Open tasks. */
  count: number;
  deleted: boolean;
};

/** What the current tool counts. `all`, `completed` and `trash` are known only while
 *  that view is shown: Rust counts the rest. */
type TaskTotals = TaskCounts & {
  all: number | null;
  completed: number | null;
  trash: number | null;
};

/** Everything a task row draws, flattened out of the wire shape.
 *
 *  A row is a projection, never authority: `pending` marks one drawn from the
 *  user's intent while native has yet to settle it.
 */
export type TaskRow = {
  id: string;
  revision: string;
  title: string;
  /** Null until the body has been read: a listing does not carry one. */
  description: string | null;
  createdAt: string | null;
  pinned: boolean;
  updatedAt: string;
  status: TaskState;
  owner: TaskOwner;
  origin: TaskOriginKind;
  dueDate: string | null;
  dueTime: string | null;
  deadline: string | null;
  duration: number | null;
  context: TaskContext | null;
  sortKey: string | null;
  work: string | null;
  nextAction: string | null;
  pending: boolean;
  area: string | null;
  /** The project, which the current tool calls a list. */
  list: string | null;
  /** No home yet: the task sits in the Inbox. */
  inbox: boolean;
  priority: TaskPriority;
  steps?: TaskStep[];
  stepCount: number;
  stepDone: number;
  completedAt: string | null;
};

export type TaskInput = {
  title: string;
  dueDate?: string | null;
  dueTime?: string | null;
  deadline?: string | null;
  duration?: number | null;
  context?: TaskContext | null;
  list?: string | null;
  inbox?: boolean;
  priority?: TaskPriority;
  /** The capture field as it read when this was submitted, when it has been
   *  emptied since. */
  draft?: string;
};

/** What a reversible action did, so a surface can offer to take it back. */
export type TaskAction = "complete" | "delete" | "restore" | "change";
export type TaskNotice = { serial: number; action: TaskAction; title: string };

/** A reversal the reader can still ask for. It re-enters the same write path as
 *  the action it undoes, so an undo is settled by native exactly like one. */
type Undoable = { id: string; action: TaskAction; title: string; run: () => Promise<boolean> };

type Patch = Partial<TaskRow>;
type Job = {
  patch: Patch;
  /** A field update, written onto whatever revision native holds. */
  set?: TaskField[];
  expect?: TaskField[];
  /** A whole-record intent, which needs the current revision to build. */
  build?: (record: ResourceRecord) => ResourceIntent | null;
  /** The intent and request id once sent, so an unanswered write is replayed, never doubled. */
  sent?: { intent: ResourceIntent; request: string };
  error: string | null;
  undo?: Undoable;
  hide?: boolean;
};
type TaskContent = Extract<ResourceRecord["draft"]["content"], { kind: "task" }>;
/** What only the task's own record says. */
type Body = {
  description: string;
  createdAt: string;
  revision: string;
  steps: TaskStep[];
  duration: number | null;
  context: TaskContext | null;
  pinned: boolean;
  origin: TaskOriginKind;
  work: string | null;
};

const emptyCounts = (): TaskTotals => ({
  inbox: 0,
  today: 0,
  overdue: 0,
  needs_you: 0,
  running: 0,
  upcoming: 0,
  all: null,
  completed: null,
  trash: null,
});

function localDay(): string {
  const date = new SvelteDate();
  return `${date.getFullYear()}-${String(date.getMonth() + 1).padStart(2, "0")}-${String(date.getDate()).padStart(2, "0")}`;
}

const originKind = (origin: TaskContent["origin"]): TaskOriginKind =>
  typeof origin === "object" ? "agent" : origin;

function bodyOf(record: ResourceRecord, task: TaskContent): Body {
  return {
    description: task.description,
    createdAt: record.created_at,
    revision: record.revision,
    steps: task.details.steps ?? [],
    duration: task.details.duration ?? null,
    context: task.context ?? null,
    pinned: record.draft.pinned,
    origin: originKind(task.origin),
    work: task.work ?? null,
  };
}

function toRow(item: ListedRow, body?: Body): TaskRow {
  return {
    id: item.id,
    revision: item.revision,
    title: item.title,
    description: body?.description ?? null,
    createdAt: body?.createdAt ?? null,
    pinned: body?.pinned ?? false,
    updatedAt: item.updated_at,
    status: item.status,
    owner: item.owner,
    origin: body?.origin ?? "you",
    dueDate: item.due_date,
    dueTime: item.due_time,
    deadline: item.deadline,
    duration: body?.duration ?? null,
    context: body?.context ?? null,
    sortKey: item.sort_key,
    work: body?.work ?? null,
    nextAction: item.next_action,
    pending: false,
    area: item.area,
    list: item.project?.id ?? null,
    inbox: item.status === "inbox",
    priority: item.priority,
    steps: body?.steps,
    stepCount: item.steps[1],
    stepDone: item.steps[0],
    completedAt: item.completed_at,
  };
}

/** A settled record as its listing row reads, keeping what only the listing knows (the
 *  project's title, the agent's label, live work) from the row it replaces. */
function listed(
  record: ResourceRecord,
  task: TaskContent,
  previous: ListedRow | undefined,
  lists: readonly TaskList[],
): ListedRow {
  const steps = task.details.steps ?? [];
  const project = task.project
    ? {
        id: task.project,
        title:
          lists.find((list) => list.id === task.project)?.title ??
          (previous?.project?.id === task.project ? previous.project.title : ""),
      }
    : null;
  return {
    id: record.id,
    revision: record.revision,
    title: record.draft.title,
    status: task.status,
    owner: task.owner,
    agent: task.owner === "you" ? null : (previous?.agent ?? null),
    area: task.area,
    project,
    priority: task.details.priority ?? "none",
    due_date: task.due_date,
    due_time: task.due_time ?? null,
    deadline: task.details.deadline ?? null,
    repeat: task.repeat !== null,
    reminder: task.reminders.length > 0,
    next_action: task.next_action,
    steps: [steps.filter((step) => step.completed).length, steps.length],
    github: previous?.github ?? null,
    live: previous?.live ?? null,
    done_by: previous?.done_by ?? null,
    completed_at: task.details.completed_at ?? null,
    updated_at: record.updated_at,
    sort_key: task.sort_key ?? null,
  };
}

/** How a written field reads back on a row, so it can be drawn before native settles. */
function patchOf(field: TaskField): Patch {
  switch (field.field) {
    case "title":
      return { title: field.value };
    case "description":
      return { description: field.value };
    case "status":
      return { status: field.value as TaskState, inbox: field.value === "inbox" };
    case "schedule":
      return { dueDate: field.date, dueTime: field.time };
    case "deadline":
      return { deadline: field.date };
    case "duration":
      return { duration: field.minutes };
    case "home":
      return { area: field.area, list: field.project, inbox: field.area === null };
    case "priority":
      return { priority: field.value };
    case "steps":
      return {
        steps: field.value,
        stepCount: field.value.length,
        stepDone: field.value.filter((step) => step.completed).length,
      };
    case "pinned":
      return { pinned: field.value };
    case "position":
      return { sortKey: field.sort_key };
    case "next":
      return { nextAction: field.text };
    case "owner":
      return { owner: field.owner === "user" ? "you" : field.owner };
    case "repeat":
    case "reminders":
      return {};
  }
}

/** The value a row holds for the same property, which is what undo writes back. */
function current(row: TaskRow, field: TaskField): TaskField | null {
  switch (field.field) {
    case "title":
      return { field: "title", value: row.title };
    case "description":
      return row.description === null ? null : { field: "description", value: row.description };
    case "status":
      return { field: "status", value: row.status };
    case "schedule":
      return { field: "schedule", date: row.dueDate, time: row.dueTime };
    case "deadline":
      return { field: "deadline", date: row.deadline };
    case "duration":
      return { field: "duration", minutes: row.duration };
    case "home":
      return { field: "home", area: row.area, project: row.list };
    case "priority":
      return { field: "priority", value: row.priority };
    case "steps":
      return row.steps ? { field: "steps", value: row.steps } : null;
    case "pinned":
      return { field: "pinned", value: row.pinned };
    case "position":
      return { field: "position", sort_key: row.sortKey };
    case "next":
      return { field: "next", text: row.nextAction };
    case "owner":
    case "repeat":
    case "reminders":
      return null;
  }
}

function byId<T extends { id: string }>(items: readonly T[]): ReadonlyMap<string, T> {
  return new Map(items.map((item) => [item.id, item]));
}

function merge<T extends { id: string }>(previous: readonly T[], next: readonly T[]): T[] {
  return [...new Map([...previous, ...next].map((row) => [row.id, row])).values()].slice(
    0,
    MAX_LISTED,
  );
}

/** A record just settled, put where its row already is or else first: at
 *  the cap, the last row loaded gives way rather than the one just saved. */
function settleInto<T extends { id: string }>(items: readonly T[], item: T): T[] {
  const at = items.findIndex((one) => one.id === item.id);
  if (at < 0) return [item, ...items].slice(0, MAX_LISTED);
  const next = [...items];
  next[at] = item;
  return next;
}

function newerRevision(candidate: string, current: string): boolean {
  const valid = (value: string) => /^[1-9][0-9]{0,18}$/u.test(value);
  return valid(candidate) && valid(current) && BigInt(candidate) > BigInt(current);
}

function sameSteps(left: readonly TaskStep[], right: readonly TaskStep[]): boolean {
  return (
    left.length === right.length &&
    left.every(
      (step, index) =>
        step.id === right[index]!.id &&
        step.title === right[index]!.title &&
        step.completed === right[index]!.completed,
    )
  );
}

const listOf = (summary: ProjectSummary): TaskList => ({
  id: summary.project.id,
  area: summary.project.area,
  title: summary.project.title,
  revision: summary.project.revision,
  count: summary.open,
  deleted: summary.project.trashed,
});

/** Settles a write: a deferred one through native's operation ledger. */
async function settled(profile: string, written: Written, id: string): Promise<Written> {
  if (written.kind !== "deferred") return written;
  const result = await settle(
    Promise.resolve({ operation_id: written.operation, accepted: true }),
    DEFERRED_WAIT_MS,
  );
  if (result.outcome === "rejected") return { kind: "refused", error: "conflict" };
  if (result.outcome === "failed" && result.reason !== "timeout")
    return { kind: "refused", error: "outcome_unknown" };
  const record = await readRecord(profile, id);
  return record.ok
    ? { kind: "applied", record: record.value }
    : { kind: "refused", error: record.error };
}

/** A host owns a query and transient edits. Rust owns task identity and outcomes.
 * Jobs keep their request identity until settlement; failed drafts survive hiding
 * the host. An earlier reply only removes its own overlay, never newer input. */
export class TaskSession {
  readonly profile: string;
  items = $state.raw<ListedRow[]>([]);
  query = $state("");
  scope = $state<TaskView>("all");
  listId = $state<string | null>(null);
  lists = $state.raw<TaskList[]>([]);
  /** Where a task made outside any list goes, and where a list is made: the area shown. */
  defaultArea = $state<string | null>(null);
  #listMutation = $state.raw<{ intent: ResourceIntent; request: string } | null>(null);
  #listFailure = $state<string | null>(null);
  #listBusy: Promise<TaskList | null> | null = null;
  day = $state("");
  trash = $state(false);
  loading = $state(false);
  error = $state<string | null>(null);
  next = $state<string | null>(null);
  counts = $state.raw<TaskTotals>(emptyCounts());
  captureDraft = $state("");
  captureContext = $state.raw<TaskContext | null>(null);
  selectedId = $state<string | null>(null);
  /** The latest reversible action worth announcing, until it is undone or replaced. */
  notice = $state.raw<TaskNotice | null>(null);
  #bodies = new SvelteMap<string, Body>();
  #drafts = new SvelteMap<string, Patch>();
  #jobs = new SvelteMap<string, Job[]>();
  #chain = new SvelteMap<string, Promise<boolean>>();
  #textTimers = new SvelteMap<string, ReturnType<typeof setTimeout>>();
  /** A text field's pending save. `settle` is the reader leaving the field,
   *  which may tidy what they typed; a pause in typing may not. */
  #commit = new SvelteMap<string, (settle: boolean) => void>();
  #undo = $state.raw<Undoable[]>([]);
  #serial = 0;
  #creation = $state.raw<{
    intent: ResourceIntent;
    request: string;
    input: TaskInput;
    /** The capture field as it read when this was submitted. */
    draft: string;
    error: string | null;
  } | null>(null);
  #creating: Promise<string | null> | null = null;
  #active = false;
  #epoch = 0;
  #listing = 0;
  #stops: (() => void)[] = [];
  #refreshTimer: ReturnType<typeof setTimeout> | undefined;
  #overviewTimer: ReturnType<typeof setTimeout> | undefined;
  #observeTimer: ReturnType<typeof setTimeout> | undefined;
  #observed = new SvelteSet<string>();
  #searchTimer: ReturnType<typeof setTimeout> | undefined;
  readonly removeCloseTask: () => void;

  constructor(profile: string) {
    this.profile = profile;
    this.removeCloseTask = registerCloseTask(() => this.flush());
  }

  /** The last projection of each listed task and the inputs it was drawn from.
   *  A row whose inputs are untouched keeps its identity, so typing in one title
   *  does not redraw every other row. Keyed by the listing entry itself, so a
   *  replaced or dropped entry takes its projection with it. */
  #drawn = new WeakMap<ListedRow, { body?: Body; jobs?: Job[]; draft?: Patch; row: TaskRow }>();

  #index = $derived(byId(this.items));

  rows: TaskRow[] = $derived.by(() => {
    const rows = this.items.flatMap((item) => {
      const body = this.#bodies.get(item.id);
      const jobs = this.#jobs.get(item.id);
      const draft = this.#drafts.get(item.id);
      if (jobs?.some((job) => job.hide && !job.error)) return [];
      const cached = this.#drawn.get(item);
      let row: TaskRow;
      if (cached && cached.body === body && cached.jobs === jobs && cached.draft === draft)
        row = cached.row;
      else {
        row = toRow(item, body);
        for (const job of jobs ?? []) row = { ...row, ...job.patch };
        row = { ...row, ...draft, pending: jobs !== undefined || draft !== undefined };
        this.#drawn.set(item, { body, jobs, draft, row });
      }
      // A failed edit stays reachable even once its row has left the view.
      if (!this.#member(row) && !jobs?.some((job) => job.error)) return [];
      return [row];
    });
    return rows;
  });

  failure = $derived(
    this.#listFailure ??
      this.#creation?.error ??
      [...this.#jobs.values()].flat().find((job) => job.error)?.error ??
      this.error,
  );
  /** Whether a write to this task is on its way to native. */
  saving(id: string): boolean {
    return this.#chain.has(id);
  }
  get active(): boolean {
    return this.#active;
  }
  get undoable() {
    return this.#undo.length > 0;
  }
  get empty() {
    return !this.loading && this.rows.length === 0 && this.failure === null;
  }
  get retained() {
    return (
      this.#jobs.size > 0 ||
      this.#drafts.size > 0 ||
      this.#creation !== null ||
      this.#listMutation !== null ||
      this.captureDraft.length > 0
    );
  }

  /** Membership native decides by query, re-checked for rows edited since. Day
   *  and completion are placed by the list's sections, which animate the exit. */
  #member(row: TaskRow): boolean {
    if (this.trash || this.query.trim()) return true;
    if (this.listId) return row.list === this.listId;
    if (this.scope === "inbox") return row.inbox;
    return true;
  }

  async start(query = "") {
    if (this.#active) return;
    this.query = query.slice(0, 200);
    this.#active = true;
    const epoch = ++this.#epoch;
    try {
      const stops = await Promise.all([
        events.resourceChanged.listen(({ payload }) => {
          if (epoch !== this.#epoch || payload.profile !== this.profile) return;
          if (payload.kind === "task") this.#observe(payload.id, payload.revision);
          else if (payload.kind === "task_list") this.#scheduleOverview();
        }),
        // Agents, GitHub and the coordinator change tasks without a resource event.
        watchSystem(this.profile, ["tasks", "projects"], () => {
          if (epoch === this.#epoch) this.#scheduleRefresh();
        }),
      ]);
      if (!this.#active || epoch !== this.#epoch) {
        for (const stop of stops) stop();
        return;
      }
      this.#stops = stops;
      await this.reload();
    } catch {
      this.error = "unavailable";
    }
  }

  stop(): void {
    if (!this.#active) return;
    this.#active = false;
    const epoch = ++this.#epoch;
    this.#listing++;
    clearTimeout(this.#searchTimer);
    clearTimeout(this.#refreshTimer);
    clearTimeout(this.#overviewTimer);
    clearTimeout(this.#observeTimer);
    this.#observed.clear();
    for (const stop of this.#stops) stop();
    this.#stops = [];
    // The rows stay, so a host shown again draws them while they are read
    // afresh instead of flashing empty; the registry lets go of a clean,
    // stopped session once others need the room.
    void this.flush().then((saved) => {
      if (epoch !== this.#epoch) return;
      this.loading = false;
      if (saved && !this.retained) this.error = null;
    });
  }

  async flush(): Promise<boolean> {
    for (const timer of this.#textTimers.values()) clearTimeout(timer);
    this.#textTimers.clear();
    const commits = [...this.#commit.values()];
    this.#commit.clear();
    for (const commit of commits) commit(true);
    await Promise.allSettled([
      ...this.#chain.values(),
      ...(this.#creating ? [this.#creating] : []),
      ...(this.#listBusy ? [this.#listBusy] : []),
    ]);
    return (
      this.#jobs.size === 0 &&
      this.#drafts.size === 0 &&
      this.#creation === null &&
      this.#listMutation === null
    );
  }

  search(value: string) {
    this.query = value.slice(0, 200);
    clearTimeout(this.#searchTimer);
    this.#searchTimer = setTimeout(() => void this.reload(false, true), SEARCH_DEBOUNCE_MS);
  }

  setView(scope: TaskView, day: string, list: string | null = this.listId) {
    if (scope === this.scope && day === this.day && list === this.listId) return;
    this.listId = list;
    this.scope = scope;
    this.day = day;
    if (this.#active) void this.reload(false, true);
  }

  showTrash(trashed: boolean) {
    if (this.trash === trashed) return;
    this.trash = trashed;
    if (this.#active) void this.reload(false, true);
  }

  async retry() {
    this.error = null;
    if (this.#creation) await this.#saveCreation();
    if (this.#listMutation) {
      if (this.#listFailure === "conflict") {
        await this.reload();
        const sent = this.#listMutation.intent;
        if (sent.kind === "update_project" || sent.kind === "trash_project") {
          const found = this.lists.find((list) => list.id === sent.id);
          if (found)
            this.#listMutation = {
              request: crypto.randomUUID(),
              intent: { ...sent, expected_revision: found.revision },
            };
        }
      }
      await this.#saveList();
    }
    for (const [id, jobs] of this.#jobs) {
      // Explicit retry after a conflict means saving the retained local version.
      // An uncertain write instead replays its exact intent and request ID.
      for (const job of jobs) {
        if (job.error !== "outcome_unknown") {
          job.sent = undefined;
          job.expect = undefined;
        }
        job.error = null;
      }
      this.#jobs.set(id, [...jobs]);
      await this.#drain(id);
    }
    await this.reload();
  }

  /** Gives up every unsaved edit and returns to what native holds. */
  async discard() {
    for (const timer of this.#textTimers.values()) clearTimeout(timer);
    this.#textTimers.clear();
    this.#commit.clear();
    this.#jobs.clear();
    this.#drafts.clear();
    this.#creation = null;
    this.#listMutation = null;
    this.#listFailure = null;
    this.error = null;
    await this.reload();
  }

  /** The Rust view the current one is read through. */
  #query(today: string, after: string | null): TaskQuery {
    const searching = this.query.trim();
    const view: TaskQuery["view"] = this.trash
      ? "trash"
      : searching
        ? "search"
        : this.listId
          ? "project"
          : this.scope === "all"
            ? "search"
            : this.scope === "completed"
              ? "done"
              : this.scope === "upcoming"
                ? { upcoming: { days: 31 } }
                : this.scope;
    return {
      view,
      today,
      area: null,
      project: !this.trash && !searching ? this.listId : null,
      search: searching,
      after,
      limit: PAGE_SIZE,
    };
  }

  async reload(more = false, reset = false) {
    clearTimeout(this.#refreshTimer);
    if (!this.#active || (more && (!this.next || this.loading))) return;
    const generation = ++this.#listing;
    this.loading = true;
    const today = this.day || localDay();
    if (!more) this.#scheduleOverview(0);
    let page = await readPage(this.profile, this.#query(today, more ? this.next : null));
    if (generation !== this.#listing || !this.#active) return;
    if (!page.ok) {
      this.loading = false;
      this.error = page.error;
      return;
    }
    let items = page.value.sections.flatMap((section) => section.rows);
    let listed = page.value.sections.reduce((sum, section) => sum + section.total, 0);
    let next = page.value.next;
    const target = more || reset ? PAGE_SIZE : Math.max(PAGE_SIZE, this.items.length);
    while (next && items.length < target) {
      page = await readPage(this.profile, this.#query(today, next));
      if (generation !== this.#listing || !this.#active) return;
      if (!page.ok) {
        this.loading = false;
        this.error = page.error;
        return;
      }
      items = merge(
        items,
        page.value.sections.flatMap((section) => section.rows),
      );
      next = page.value.next;
    }
    if (more) listed = this.#listedTotal ?? listed;
    this.error = null;
    this.loading = false;
    this.#listedTotal = listed;
    this.counts = this.#totals(page.value.counts, listed);
    // Keep a failed edit reachable even when its authoritative row left the query.
    const retained = this.items.filter(
      (item) =>
        (this.#jobs.has(item.id) || this.#drafts.has(item.id)) &&
        !items.some((one) => one.id === item.id),
    );
    this.items = more ? merge(this.items, items) : merge(items, retained);
    this.next = next;
    if (!more) this.#prune();
    const selected = this.items.find((item) => item.id === this.selectedId);
    if (selected && this.#bodies.get(selected.id)?.revision !== selected.revision)
      void this.load(selected.id);
  }

  #listedTotal: number | null = null;

  #totals(counts: TaskCounts, listed: number | null): TaskTotals {
    const shown = (view: TaskView) =>
      !this.trash && !this.query.trim() && !this.listId && this.scope === view ? listed : null;
    return {
      ...counts,
      all: shown("all"),
      completed: shown("completed"),
      trash: this.trash && !this.query.trim() ? listed : null,
    };
  }

  async load(id: string): Promise<void> {
    this.selectedId = id;
    const revision = this.items.find((item) => item.id === id)?.revision;
    if (this.#bodies.get(id)?.revision === revision) return;
    const found = await readRecord(this.profile, id);
    if (!found.ok || found.value.draft.content.kind !== "task") {
      this.error = found.ok ? "unavailable" : found.error;
      return;
    }
    this.#accept(found.value);
  }

  async create(input: TaskInput): Promise<string | null> {
    const title = input.title.trim().slice(0, 256);
    const pending = this.#creation;
    if (pending) {
      // The same text again is a retry of the capture that failed, never a
      // second task; different text waits until the earlier one has landed.
      const settled = await this.#saveCreation();
      if (settled === null || pending.input.title.trim() === title) return settled;
    }
    if (!title) return null;
    const list = input.list === undefined ? this.listId : input.list;
    const project = this.lists.find((entry) => entry.id === list) ?? null;
    const area = project?.area ?? (input.inbox ? null : this.defaultArea);
    const draft: ResourceDraft = {
      title,
      pinned: false,
      related: [],
      content: {
        kind: "task",
        details: {
          priority: input.priority ?? "none",
          steps: [],
          completed_at: null,
          deadline: input.deadline ?? null,
          duration: input.duration ?? null,
        },
        description: "",
        completed: false,
        status: area ? "ready" : "inbox",
        owner: "you",
        origin: "you",
        area,
        project: project?.id ?? null,
        agent: null,
        next_action: null,
        repeat: null,
        reminders: [],
        due_date: input.dueDate ?? null,
        due_time: input.dueDate ? (input.dueTime ?? null) : null,
        context: input.context
          ? { url: input.context.url, title: input.context.title.slice(0, 256) }
          : null,
        sort_key: null,
        work: null,
      },
    };
    this.#creation = {
      input: { ...input, title },
      draft: input.draft ?? this.captureDraft,
      error: null,
      request: crypto.randomUUID(),
      intent: intent.create(draft),
    };
    return this.#saveCreation();
  }

  #saveCreation(): Promise<string | null> {
    if (this.#creating) return this.#creating;
    const creation = this.#creation;
    if (!creation) return Promise.resolve(null);
    this.#creating = (async () => {
      const written = await submit(this.profile, creation.intent, creation.request);
      if (written.kind !== "applied") {
        const error = written.kind === "refused" ? written.error : "outcome_unknown";
        this.#creation = { ...creation, error };
        return null;
      }
      const record = written.record;
      this.#creation = null;
      // Settled from anywhere, a retry included, the capture is spent; words
      // typed since are a different task and stay.
      if (this.captureDraft === creation.draft) {
        this.captureDraft = "";
        this.captureContext = null;
      }
      this.#accept(record);
      this.#remember({
        id: record.id,
        action: "change",
        title: record.draft.title,
        run: () => this.setTrashed(record.id, true, false),
      });
      this.#scheduleOverview();
      return record.id;
    })().finally(() => {
      this.#creating = null;
    });
    return this.#creating;
  }

  /** Completing goes through Rust's one completion path, which rolls a repeat
   *  forward and stops an agent at work. Reopening a task with no home returns it
   *  to the Inbox: only a task with an area can be ready. */
  setStatus(id: string, status: TaskState, reversible = true): Promise<boolean> {
    const row = this.#row(id);
    if (status === "done" && row?.status !== "done") return this.#complete(id, reversible);
    const value = status === "ready" && row && row.area === null ? "inbox" : status;
    return this.#update(id, [{ field: "status", value }], { reversible, action: "change" });
  }

  #complete(id: string, reversible: boolean): Promise<boolean> {
    const row = this.#row(id);
    const before = row?.status;
    return this.#enqueue(id, {
      patch: { status: "done" },
      build: (record) => intent.complete(id, record.revision),
      error: null,
      undo:
        reversible && row && before
          ? {
              id,
              action: "complete",
              title: row.title,
              run: () =>
                this.#update(id, [{ field: "status", value: before }], { reversible: false }),
            }
          : undefined,
    });
  }

  move(id: string, status: TaskState, sortKey: string | null, reversible = true) {
    if (status === "done") {
      void this.setPosition(id, sortKey);
      return this.#complete(id, reversible);
    }
    // A reorder leaves the state alone: one Zephium set, such as running, is not the
    // reader's to write, even unchanged.
    const moved = this.#row(id)?.status !== status;
    return this.#update(
      id,
      [
        ...(moved ? [{ field: "status", value: status } as TaskField] : []),
        { field: "position", sort_key: sortKey },
      ],
      { reversible, action: "change" },
    );
  }

  setPinned(id: string, pinned: boolean) {
    return this.#update(id, [{ field: "pinned", value: pinned }]);
  }

  schedule(id: string, dueDate: string | null, dueTime: string | null = null, reversible = true) {
    return this.#update(
      id,
      [{ field: "schedule", date: dueDate, time: dueDate === null ? null : dueTime }],
      { reversible },
    );
  }

  /** A manual position, which drag and its keyboard equal write. */
  setPosition(id: string, sortKey: string | null) {
    return this.#update(id, [{ field: "position", sort_key: sortKey }], { reversible: false });
  }

  setDeadline(id: string, deadline: string | null) {
    return this.#update(id, [{ field: "deadline", date: deadline }]);
  }

  setDuration(id: string, minutes: number | null) {
    return this.#update(id, [{ field: "duration", minutes }]);
  }

  /** Files a task in a list (a project, which also names its area), in the area shown
   *  with no list, or back in the Inbox. */
  organize(id: string, list: string | null, inbox = false) {
    const project = list ? this.lists.find((entry) => entry.id === list) : undefined;
    const row = this.#row(id);
    const area = inbox ? null : (project?.area ?? row?.area ?? this.defaultArea);
    return this.#update(id, [
      { field: "home", area, project: area ? (project?.id ?? null) : null },
    ]);
  }

  prioritize(id: string, priority: TaskPriority) {
    return this.#update(id, [{ field: "priority", value: priority }]);
  }

  rename(id: string, title: string) {
    this.#edit(id, "title", title.slice(0, 256));
  }

  describe(id: string, description: string) {
    // Rust bounds UTF-8 bytes; 4096 UTF-16 units never exceed its 16 KiB limit.
    this.#edit(id, "description", description.slice(0, 4096));
  }

  #edit(id: string, field: "title" | "description", value: string) {
    const key = `${field}:${id}`;
    this.#drafts.set(id, { ...this.#drafts.get(id), [field]: value });
    clearTimeout(this.#textTimers.get(key));
    // The base is what this typing replaces, taken when it began and never from
    // a draft: a draft is not what native holds, so expecting it would conflict.
    if (!this.#commit.has(key)) {
      const base = this.#settled(id)?.[field] ?? null;
      const commit = (settle: boolean) => {
        const raw = this.#drafts.get(id)?.[field];
        if (raw === undefined || raw === null) return;
        if (field === "title" && !raw.trim()) {
          // A blank title is a word being retyped, not a save; leaving it
          // blank gives the old title back.
          if (settle) this.#dropDraft(id, field);
          else this.#commit.set(key, commit);
          return;
        }
        this.#dropDraft(id, field);
        // Trimming while the field is in use would rewrite it under the
        // caret, so a trailing space is kept until the reader leaves.
        const text = field === "title" && settle ? raw.trim() : raw;
        if (text === base) return;
        void this.#update(id, [{ field, value: text }], {
          reversible: false,
          expect: base === null ? [] : [{ field, value: base }],
        });
      };
      this.#commit.set(key, commit);
    }
    this.#debounce(key);
  }

  renameStep(id: string, stepId: string, title: string) {
    const base = this.#settled(id)?.steps;
    if (!base) return;
    const steps = (this.#drafts.get(id)?.steps ?? base).map((step) =>
      step.id === stepId ? { ...step, title: title.slice(0, 256) } : step,
    );
    this.#drafts.set(id, { ...this.#drafts.get(id), steps });
    const key = `steps:${id}`;
    clearTimeout(this.#textTimers.get(key));
    if (!this.#commit.has(key)) {
      const commit = (settle: boolean) => {
        const draft = this.#drafts.get(id)?.steps;
        if (!draft) return;
        if (!settle && draft.some((step) => !step.title.trim())) {
          this.#commit.set(key, commit);
          return;
        }
        this.#dropDraft(id, "steps");
        // A step left blank keeps the title it had.
        const value = settle
          ? draft.flatMap((step) => {
              const title = step.title.trim() || base.find((old) => old.id === step.id)?.title;
              return title ? [{ ...step, title }] : [];
            })
          : draft;
        if (sameSteps(value, base)) return;
        void this.#update(id, [{ field: "steps", value }], {
          reversible: false,
          expect: [{ field: "steps", value: base }],
        });
      };
      this.#commit.set(key, commit);
    }
    this.#debounce(key);
  }

  /** Saves whatever is being typed into a task now, as leaving its fields
   *  does; every task's when no id is given. */
  commitText(id?: string) {
    for (const [key, commit] of [...this.#commit]) {
      if (id !== undefined && key.slice(key.indexOf(":") + 1) !== id) continue;
      clearTimeout(this.#textTimers.get(key));
      this.#textTimers.delete(key);
      this.#commit.delete(key);
      commit(true);
    }
  }

  #dropDraft(id: string, field: keyof Patch) {
    const remaining = { ...this.#drafts.get(id) };
    delete remaining[field];
    if (Object.keys(remaining).length) this.#drafts.set(id, remaining);
    else this.#drafts.delete(id);
  }

  /** What native holds plus writes on their way, without anything still
   *  being typed. */
  #settled(id: string): TaskRow | undefined {
    const item = this.#index.get(id);
    if (!item) return undefined;
    let row = toRow(item, this.#bodies.get(id));
    for (const job of this.#jobs.get(id) ?? []) row = { ...row, ...job.patch };
    return row;
  }

  async updateSteps(id: string, steps: TaskStep[]) {
    if (!(await this.flush())) return false;
    const value = steps.map((step) => ({
      id: step.id,
      title: step.title,
      completed: step.completed,
    }));
    return this.#update(id, [{ field: "steps", value }], { reversible: false });
  }

  setTrashed(id: string, trashed: boolean, reversible = true): Promise<boolean> {
    const title = this.#row(id)?.title ?? "";
    return this.#enqueue(id, {
      patch: {},
      build: (record) =>
        trashed ? intent.trash(id, record.revision) : intent.restore(id, record.revision),
      error: null,
      hide: trashed !== this.trash,
      undo: reversible
        ? {
            id,
            action: trashed ? "delete" : "restore",
            title,
            run: () => this.setTrashed(id, !trashed, false),
          }
        : undefined,
    });
  }

  async undo(): Promise<void> {
    const entry = this.#undo.at(-1);
    if (!entry) return;
    this.#undo = this.#undo.slice(0, -1);
    this.notice = null;
    await entry.run();
  }

  dismissNotice() {
    this.notice = null;
  }

  #remember(entry: Undoable) {
    this.#undo = [...this.#undo, entry].slice(-UNDO_DEPTH);
    if (entry.action !== "change")
      this.notice = { serial: ++this.#serial, action: entry.action, title: entry.title };
  }

  #row(id: string): TaskRow | undefined {
    return this.rows.find((row) => row.id === id);
  }

  #debounce(key: string) {
    this.#textTimers.set(
      key,
      setTimeout(() => {
        this.#textTimers.delete(key);
        const commit = this.#commit.get(key);
        this.#commit.delete(key);
        commit?.(false);
      }, TEXT_DEBOUNCE_MS),
    );
  }

  #update(
    id: string,
    set: TaskField[],
    options: { reversible?: boolean; action?: TaskAction; expect?: TaskField[] } = {},
  ): Promise<boolean> {
    const row = this.#row(id);
    const inverse = row ? set.map((field) => current(row, field)) : [];
    const undo =
      options.reversible !== false && row && inverse.every((field) => field !== null)
        ? {
            id,
            action: options.action ?? "change",
            title: row.title,
            run: () => this.#update(id, inverse as TaskField[], { reversible: false }),
          }
        : undefined;
    return this.#enqueue(id, {
      patch: Object.assign({}, ...set.map(patchOf)) as Patch,
      set,
      expect: options.expect,
      error: null,
      undo,
    });
  }

  #enqueue(id: string, job: Job): Promise<boolean> {
    if (id.startsWith(PLACEHOLDER)) return Promise.resolve(false);
    this.#jobs.set(id, [...(this.#jobs.get(id) ?? []), job]);
    return this.#drain(id);
  }

  #drain(id: string): Promise<boolean> {
    const running = this.#chain.get(id);
    if (running) return running;
    const run = (async () => {
      let counted = false;
      while (this.#jobs.get(id)?.length) {
        const job = this.#jobs.get(id)![0]!;
        if (job.error) return false;
        if (!job.sent) {
          let built: ResourceIntent | null;
          if (job.set) built = intent.update(id, job.set, job.expect ?? []);
          else {
            const found = await readRecord(this.profile, id);
            if (!found.ok || found.value.draft.content.kind !== "task") {
              this.#fail(id, job, found.ok ? "unavailable" : found.error);
              return false;
            }
            built = job.build?.(found.value) ?? null;
          }
          if (!built) {
            this.#fail(id, job, "invalid");
            return false;
          }
          job.sent = { intent: built, request: crypto.randomUUID() };
        }
        const written = await settled(
          this.profile,
          await submit(this.profile, job.sent.intent, job.sent.request),
          id,
        );
        if (written.kind !== "applied") {
          this.#fail(id, job, written.kind === "refused" ? written.error : "outcome_unknown");
          return false;
        }
        this.#accept(written.record);
        const rest = this.#jobs.get(id)!.slice(1);
        if (rest.length) this.#jobs.set(id, rest);
        else this.#jobs.delete(id);
        if (job.undo) this.#remember(job.undo);
        counted ||= !job.set || job.set.some((field) => COUNTED.has(field.field));
      }
      // Totals only move with what places a task; typing a title moves none.
      if (counted) this.#scheduleOverview();
      return true;
    })().finally(() => this.#chain.delete(id));
    this.#chain.set(id, run);
    return run;
  }

  #fail(id: string, job: Job, error: string) {
    job.error = error;
    this.#jobs.set(id, [...this.#jobs.get(id)!]);
  }

  #accept(record: ResourceRecord) {
    const task = record.draft.content;
    // A session nobody is viewing, such as the launcher's capture, keeps no
    // projection: it would only grow with every task it saves.
    if (task.kind !== "task" || !this.#active) return;
    const old = this.#index.get(record.id);
    if (old && BigInt(old.revision) > BigInt(record.revision)) return;
    if (record.trashed !== this.trash) {
      this.items = this.items.filter((item) => item.id !== record.id);
      this.#prune();
      return;
    }
    this.items = settleInto(this.items, listed(record, task, old, this.lists));
    this.#bodies.set(record.id, bodyOf(record, task));
  }

  /** Another host or actor changed a task. Fetch just that task rather than
   *  reloading every loaded page; a search needs native's matching, so reloads. */
  #observe(id: string, revision: string) {
    const known = this.#index.get(id);
    if (known && !newerRevision(revision, known.revision)) return;
    if (this.#chain.has(id)) return;
    // A task created here is announced before its reply arrives, and the reply
    // carries the record; only what is still unknown after it needs reading.
    if (!known && this.#creating) {
      void this.#creating.then(() => this.#observe(id, revision));
      return;
    }
    if (!known && this.query.trim()) {
      this.#scheduleRefresh();
      return;
    }
    this.#observed.add(id);
    clearTimeout(this.#observeTimer);
    this.#observeTimer = setTimeout(() => void this.#fetchObserved(), REFRESH_DEBOUNCE_MS);
  }

  async #fetchObserved() {
    const ids = [...this.#observed];
    this.#observed.clear();
    const epoch = this.#epoch;
    for (const id of ids) {
      const found = await readRecord(this.profile, id);
      if (epoch !== this.#epoch) return;
      if (found.ok) this.#accept(found.value);
      else if (found.error === "not_found") {
        this.items = this.items.filter((item) => item.id !== id);
        this.#prune();
      }
    }
    this.#scheduleOverview();
  }

  /** Lets go of what was read for tasks no longer listed. */
  #prune() {
    const listed = this.#index;
    for (const id of [...this.#bodies.keys()]) if (!listed.has(id)) this.#bodies.delete(id);
  }

  /** Makes a list (a project in the area shown) or renames one. */
  async saveList(title: string, id?: string): Promise<TaskList | null> {
    if (this.#listMutation) return this.#saveList();
    const found = this.lists.find((list) => list.id === id);
    const value = title.trim().slice(0, 64);
    if (!value) return null;
    const area = found?.area ?? this.defaultArea;
    if (!found && !area) {
      this.#listFailure = "needs_area";
      return null;
    }
    this.#listMutation = {
      request: crypto.randomUUID(),
      intent: found
        ? intent.updateProject(found.id, found.revision, [{ field: "title", value }])
        : intent.createProject({
            area: area!,
            title: value,
            goal: "",
            state: "active",
            start: null,
            target: null,
            sort_key: null,
          }),
    };
    return this.#saveList();
  }

  /** Moves a list to the trash; its tasks stay in its area. */
  async deleteList(id: string): Promise<boolean> {
    if (this.#listMutation) return false;
    const found = this.lists.find((list) => list.id === id);
    if (!found) return false;
    this.#listMutation = {
      request: crypto.randomUUID(),
      intent: intent.trashProject(id, found.revision),
    };
    return (await this.#saveList()) !== null;
  }

  #saveList(): Promise<TaskList | null> {
    if (this.#listBusy) return this.#listBusy;
    const mutation = this.#listMutation;
    if (!mutation) return Promise.resolve(null);
    this.#listBusy = (async () => {
      const written = await submit(this.profile, mutation.intent, mutation.request);
      if (written.kind !== "project") {
        this.#listFailure = written.kind === "refused" ? written.error : "outcome_unknown";
        return null;
      }
      const project = written.project;
      const list: TaskList = {
        id: project.id,
        area: project.area,
        title: project.title,
        revision: project.revision,
        count: this.lists.find((entry) => entry.id === project.id)?.count ?? 0,
        deleted: project.trashed,
      };
      this.#listFailure = null;
      this.#listMutation = null;
      this.lists = this.lists.filter((entry) => entry.id !== list.id);
      if (!list.deleted)
        this.lists = [...this.lists, list].sort((a, b) => a.title.localeCompare(b.title));
      // Trashing a list moves its tasks to the area's loose tasks, which only a reload shows.
      if (list.deleted) this.#scheduleRefresh();
      return list;
    })().finally(() => (this.#listBusy = null));
    return this.#listBusy;
  }

  #scheduleRefresh() {
    if (!this.#active) return;
    clearTimeout(this.#refreshTimer);
    this.#refreshTimer = setTimeout(() => void this.reload(), REFRESH_DEBOUNCE_MS);
  }

  /** Counts and lists only: a settled write already carries its own record. */
  #scheduleOverview(after = REFRESH_DEBOUNCE_MS) {
    if (!this.#active) return;
    clearTimeout(this.#overviewTimer);
    this.#overviewTimer = setTimeout(async () => {
      const epoch = this.#epoch;
      const read = await readOverview(this.profile, this.day || localDay());
      if (epoch !== this.#epoch || !read.ok) return;
      this.counts = this.#totals(read.value.counts, this.#listedTotal);
      this.lists = read.value.projects
        .filter((summary) => !summary.project.trashed)
        .map(listOf)
        .sort((a, b) => a.title.localeCompare(b.title));
    }, after);
  }
}

/** What is due by `today`, overdue included, without a page of rows: for a
 *  surface that shows how much is left rather than what it is. */
export async function taskCounts(profile: string, today: string): Promise<TaskCounts | null> {
  const read = await readOverview(profile, today);
  return read.ok ? read.value.counts : null;
}

/** Sessions kept for hosts to come back to, beyond which the one used least
 *  recently is let go. One that is showing, or that holds anything unsaved,
 *  is never let go to make room. */
const MAX_SESSIONS = 6;
type Kept = { session: TaskSession; dispose: () => void; used: number };
const sessions = new SvelteMap<string, Kept>();
let uses = 0;
let watching = false;
/** A hidden window may be closed or suspended without another chance to
 *  save, so what is being typed is saved as it hides. */
function watchVisibility() {
  if (watching || typeof document === "undefined") return;
  watching = true;
  document.addEventListener("visibilitychange", () => {
    if (document.visibilityState !== "hidden") return;
    for (const { session } of sessions.values()) session.commitText();
  });
}
function makeRoom() {
  while (sessions.size >= MAX_SESSIONS) {
    let oldest: [string, Kept] | undefined;
    for (const entry of sessions)
      if (
        !entry[1].session.active &&
        !entry[1].session.retained &&
        (!oldest || entry[1].used < oldest[1].used)
      )
        oldest = entry;
    if (!oldest) return;
    const [key, { session, dispose }] = oldest;
    sessions.delete(key);
    session.removeCloseTask();
    dispose();
  }
}
export function taskSession(profile: string, host: string): TaskSession {
  const key = `${profile}:${host}`;
  const existing = sessions.get(key);
  if (existing) {
    existing.used = ++uses;
    return existing.session;
  }
  watchVisibility();
  makeRoom();
  // Built under its own root: a session outlives the view that first asked for
  // it, and deriveds created during that view's setup would die with it.
  let built: TaskSession | undefined;
  const dispose = $effect.root(() => {
    built = new TaskSession(profile);
  });
  // Without a DOM there is no reactive owner to escape, and no root either.
  const session = built ?? new TaskSession(profile);
  sessions.set(key, { session, dispose, used: ++uses });
  return session;
}
