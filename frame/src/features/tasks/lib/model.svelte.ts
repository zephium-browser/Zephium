import { SvelteMap, SvelteSet } from "svelte/reactivity";
import { AreasSession } from "$domain/areas";
import {
  ProjectsSession,
  TaskViewSession,
  TaskWrites,
  captureTask,
  field,
  type TaskField,
} from "$domain/tasks";
import type {
  CaptureContext,
  Project_Serialize as Project,
  ProjectField,
  ResourceError,
  TaskAgent,
  TaskOwner_Serialize as TaskOwner,
  TaskPriority,
  TaskRow_Serialize as TaskRow,
  TaskState_Serialize as TaskState,
} from "$shared/ipc/bindings";
import * as m from "$shared/i18n/messages";
import { neighbours, shiftPriority } from "./entries";
import { DAY_WORDS, refusalText, retryable, type Names } from "./labels";
import { samePlace, scopeOf, type Place } from "./place";
import { Selection } from "./selection.svelte";
import type { Choice } from "./menus";
import { reorderKeys } from "./task-order";
import { shortDay } from "./calendar";
import { today } from "./day.svelte";

type Outcome = Awaited<ReturnType<TaskWrites["update"]>>;
type Intent = Parameters<TaskWrites["run"]>[1];

/** What the tool says after the person's own action, and what they can do about it. */
export type Notice =
  | { kind: "done"; text: string; undo: (() => void) | null }
  | { kind: "refused"; text: string; retry: (() => void) | null }
  | { kind: "pending"; text: string };

/** A question asked before an action that stops someone else's work. */
export type Prompt = { title: string; action: string; confirm: () => void };

const UNDO_DEPTH = 20;
/** How long a finished row stays in sight, ticked, before it leaves the list. */
const LINGER = 520;
const PARALLEL = 8;

const landed = (outcome: Outcome) =>
  outcome.kind === "applied" ||
  outcome.kind === "created" ||
  outcome.kind === "project" ||
  outcome.kind === "settled";

const closed = (state: TaskState) => state === "done" || state === "cancelled";
const working = (state: TaskState) => state === "running" || state === "needs_you";

/** The row's agent as an owner write names it. Model and folder stay the area's. */
export const agentOf = (provider: TaskAgent["provider"]): TaskAgent => ({
  provider,
  acp_agent: null,
  model: null,
  folder: null,
});

/**
 * The Tasks tool's state for one profile: where it looks, what is selected and open, and
 * the person's writes. Rows are always Rust's projection; a write shows as pending until
 * native answers, a refusal is said with its reason, and only a landed write is offered
 * for undo.
 */
export class TasksModel {
  readonly profile: string;
  readonly view: TaskViewSession;
  readonly projects: ProjectsSession;
  readonly areas: AreasSession;
  readonly writes: TaskWrites;
  readonly selection = new Selection();
  /** Foldable sections the person opened. */
  readonly unfolded = new SvelteSet<string>();
  place = $state.raw<Place>({ kind: "today" });
  query = $state("");
  /** The task whose detail is open. */
  opened = $state<string | null>(null);
  layout = $state<"list" | "board" | "timeline">("list");
  /** A day Upcoming's week strip asked the list to bring into view. */
  jump = $state<string | null>(null);
  notice = $state.raw<Notice | null>(null);
  prompt = $state.raw<Prompt | null>(null);
  #undo: { text: string; run: () => Promise<Outcome> }[] = [];
  #onplace: (place: Place) => void;

  constructor(
    profile: string,
    options: { place?: Place; query?: string; onplace?: (place: Place) => void } = {},
  ) {
    this.profile = profile;
    this.place = options.place ?? { kind: "today" };
    this.query = options.query ?? "";
    this.#onplace = options.onplace ?? (() => {});
    this.view = new TaskViewSession(profile, scopeOf(this.place, this.query), today);
    this.projects = new ProjectsSession(profile, today);
    this.areas = new AreasSession(profile);
    this.writes = new TaskWrites(profile);
  }

  async start() {
    await Promise.all([this.view.start(), this.projects.start(), this.areas.start()]);
  }

  dispose() {
    this.view.dispose();
    this.projects.dispose();
    this.areas.dispose();
    this.#undo = [];
  }

  names: Names = {
    area: (id) => this.areas.find(id)?.space.name ?? null,
    project: (id) => this.projects.find(id)?.project.title ?? null,
  };

  /** The area a place belongs to, for the composer's home and the timeline. */
  get area(): string | null {
    if (this.place.kind === "area") return this.place.area;
    if (this.place.kind === "project")
      return this.projects.find(this.place.project)?.project.area ?? null;
    return null;
  }

  row(id: string): TaskRow | undefined {
    return this.view.rows.find((row) => row.id === id);
  }

  go(place: Place) {
    if (samePlace(place, this.place) && !this.query) return;
    this.place = place;
    this.selection.clear();
    this.selection.set(null);
    this.unfolded.clear();
    if (place.kind !== "project" && this.layout === "board") this.layout = "list";
    if (place.kind !== "area" && this.layout === "timeline") this.layout = "list";
    this.view.setScope(scopeOf(place, this.query));
    this.#onplace(place);
  }

  search(text: string) {
    if (text === this.query) return;
    this.query = text;
    this.selection.clear();
    this.view.setScope(scopeOf(this.place, text));
  }

  /** A place that no longer exists falls back to Today and says why. */
  verifyPlace() {
    const place = this.place;
    if (
      place.kind === "area" &&
      !this.areas.loading &&
      !this.areas.error &&
      this.areas.areas.length
    ) {
      if (!this.areas.find(place.area)) this.#fallBack(m.tasks_area_gone());
    } else if (place.kind === "project" && !this.projects.loading && !this.projects.error) {
      const project = this.projects.find(place.project);
      if (this.projects.projects.length && (!project || project.project.trashed))
        this.#fallBack(m.tasks_project_gone());
    }
  }

  #fallBack(text: string) {
    this.go({ kind: "today" });
    this.notice = { kind: "pending", text };
  }

  refresh() {
    void this.view.refresh();
    void this.projects.refresh();
  }

  dismiss() {
    this.notice = null;
  }

  /** Says how a write settled. A landed one may be undone; a refused one names why. */
  #settle(
    outcome: Outcome,
    done: string | null,
    undo: (() => Promise<Outcome>) | null,
    retry: () => void,
  ) {
    if (landed(outcome)) {
      this.refresh();
      if (done === null) return true;
      if (undo) {
        this.#undo.push({ text: done, run: undo });
        if (this.#undo.length > UNDO_DEPTH) this.#undo.shift();
      }
      this.notice = { kind: "done", text: done, undo: undo ? () => void this.undo() : null };
      return true;
    }
    if (outcome.kind === "pending") {
      this.notice = { kind: "pending", text: m.tasks_pending() };
      return false;
    }
    if (outcome.kind === "refused") this.#refused(outcome.error, retry);
    return false;
  }

  #refused(error: ResourceError, retry: () => void) {
    if (error === "conflict" || error === "not_found") this.refresh();
    this.notice = {
      kind: "refused",
      text: refusalText(error),
      retry: retryable(error) ? retry : null,
    };
  }

  async undo() {
    const last = this.#undo.pop();
    if (!last) return;
    const outcome = await last.run();
    if (landed(outcome)) {
      this.refresh();
      this.notice = { kind: "done", text: m.task_announce_undone(), undo: null };
    } else if (outcome.kind === "refused") this.#refused(outcome.error, () => void this.undo());
  }

  /** One field write with `expect` on that field, undone by writing the old value back. */
  async update(
    row: TaskRow,
    set: TaskField[],
    expect: TaskField[],
    done: string | null,
  ): Promise<Outcome> {
    const outcome = await this.writes.update(row.id, set, expect);
    this.#settle(
      outcome,
      done,
      expect.length ? () => this.writes.update(row.id, expect, set) : null,
      () => void this.update(row, set, expect, done),
    );
    return outcome;
  }

  /** Completes or reopens. Completing a task an agent is on stops the agent first, which
   *  is asked about and settles on native's ledger. */
  toggle(row: TaskRow) {
    if (closed(row.status)) {
      void this.update(
        row,
        [field.state("ready")],
        [field.state(row.status)],
        m.tasks_notice_reopened(),
      );
      return;
    }
    if (working(row.status)) {
      this.prompt = {
        title: m.tasks_stop_and_done_title({ agent: row.agent?.label ?? m.tasks_an_agent() }),
        action: m.tasks_stop_and_done(),
        confirm: () => {
          this.prompt = null;
          this.notice = { kind: "pending", text: m.tasks_notice_stopping() };
          void this.#complete(row);
        },
      };
      return;
    }
    void this.#complete(row);
  }

  /** Rows native has just completed, shown finished where they were until they leave. */
  readonly finishing = new SvelteMap<string, TaskRow>();

  async #complete(row: TaskRow): Promise<Outcome> {
    const outcome = await this.writes.complete(row.id, row.revision);
    if (landed(outcome)) {
      this.finishing.set(row.id, { ...row, status: "done" });
      setTimeout(() => this.finishing.delete(row.id), LINGER);
    }
    const day = row.repeat && row.due_date ? shortDay(row.due_date, today(), DAY_WORDS) : null;
    const back: TaskField[] = [field.state(row.status)];
    if (row.repeat) back.push(field.schedule(row.due_date, row.due_time));
    this.#settle(
      outcome,
      day ? m.tasks_notice_repeat({ day }) : m.task_notice_completed(),
      () => this.writes.update(row.id, back),
      () => void this.#complete(row),
    );
    return outcome;
  }

  setState(row: TaskRow, state: TaskState) {
    if (state === "done") return this.toggle(row);
    void this.update(
      row,
      [field.state(state)],
      [field.state(row.status)],
      m.tasks_notice_changed(),
    );
  }

  priority(row: TaskRow, priority: TaskPriority) {
    if (priority === row.priority) return;
    void this.update(row, [field.priority(priority)], [field.priority(row.priority)], null);
  }

  shiftPriority(row: TaskRow, delta: 1 | -1) {
    this.priority(row, shiftPriority(row.priority, delta));
  }

  schedule(row: TaskRow, date: string | null, time: string | null) {
    const text =
      date === null
        ? m.tasks_notice_unscheduled()
        : m.tasks_notice_scheduled({ day: shortDay(date, today(), DAY_WORDS) });
    void this.update(
      row,
      [field.schedule(date, time)],
      [field.schedule(row.due_date, row.due_time)],
      text,
    );
  }

  move(row: TaskRow, area: string | null, project: string | null) {
    const where = project
      ? (this.names.project(project) ?? "")
      : area
        ? (this.names.area(area) ?? "")
        : m.tasks_place_inbox();
    void this.update(
      row,
      [field.home(area, project)],
      [field.home(row.area, row.project?.id ?? null)],
      m.tasks_notice_moved({ place: where }),
    );
  }

  /** The owner as it was cannot be named exactly from a row (its model and folder are the
   *  area's), so this write carries no expectation. */
  owner(row: TaskRow, owner: TaskOwner, agent: TaskAgent | null) {
    void this.update(row, [field.owner(owner, agent)], [], m.tasks_notice_changed());
  }

  async trash(row: TaskRow): Promise<Outcome> {
    const outcome = await this.writes.run(row.id, {
      kind: "trash",
      id: row.id,
      expected_revision: row.revision,
    });
    const revision = outcome.kind === "applied" ? outcome.record.revision : null;
    this.#settle(
      outcome,
      m.task_notice_deleted(),
      revision
        ? () =>
            this.writes.run(row.id, { kind: "restore", id: row.id, expected_revision: revision })
        : null,
      () => void this.trash(row),
    );
    if (landed(outcome) && this.opened === row.id) this.opened = null;
    return outcome;
  }

  async restore(row: TaskRow) {
    const outcome = await this.writes.run(row.id, {
      kind: "restore",
      id: row.id,
      expected_revision: row.revision,
    });
    this.#settle(outcome, m.task_notice_restored(), null, () => void this.restore(row));
  }

  /** Moves a row one place within its section. */
  async reorder(row: TaskRow, delta: 1 | -1) {
    const ordered = neighbours(this.view.sections, row.id, delta);
    if (!ordered) return;
    const keys = Object.entries(reorderKeys(ordered, row.id));
    const results = await Promise.all(
      keys.map(([id, key]) => this.writes.update(id, [field.position(key)])),
    );
    const failed = results.find((outcome) => outcome.kind === "refused");
    if (failed?.kind === "refused")
      this.#refused(failed.error, () => void this.reorder(row, delta));
    else this.refresh();
  }

  async startAgent(row: TaskRow) {
    this.notice = {
      kind: "pending",
      text: m.tasks_notice_starting({ agent: row.agent?.label ?? m.tasks_an_agent() }),
    };
    await this.#deferred(row, { kind: "start_agent", task: row.id });
  }

  async stopAgent(row: TaskRow) {
    this.notice = { kind: "pending", text: m.tasks_notice_stopping() };
    await this.#deferred(row, { kind: "stop_agent", task: row.id });
  }

  /** Work native finishes on its own ledger: the notice stays until it has. */
  async #deferred(row: TaskRow, request: Intent) {
    const outcome = await this.writes.run(row.id, request);
    if (landed(outcome)) {
      this.refresh();
      this.notice = null;
    } else this.#settle(outcome, null, null, () => void this.#deferred(row, request));
  }

  /** One action over several rows, at most eight at a time, said once for all. */
  async bulk(ids: readonly string[], act: (row: TaskRow) => Promise<Outcome>) {
    const rows = ids.flatMap((id) => this.row(id) ?? []);
    const outcomes: Outcome[] = [];
    for (let at = 0; at < rows.length; at += PARALLEL)
      outcomes.push(...(await Promise.all(rows.slice(at, at + PARALLEL).map(act))));
    const failed = outcomes.filter((outcome) => !landed(outcome)).length;
    this.refresh();
    this.selection.clear();
    this.notice =
      failed === 0
        ? { kind: "done", text: m.tasks_notice_bulk({ count: rows.length }), undo: null }
        : {
            kind: "refused",
            text: m.tasks_notice_bulk_failed({ failed, count: rows.length }),
            retry: null,
          };
  }

  bulkComplete(ids: readonly string[]) {
    return this.bulk(ids, (row) =>
      closed(row.status) || working(row.status)
        ? Promise.resolve<Outcome>({ kind: "settled" })
        : this.writes.complete(row.id, row.revision),
    );
  }

  bulkSchedule(ids: readonly string[], date: string | null) {
    return this.bulk(ids, (row) =>
      this.writes.update(
        row.id,
        [field.schedule(date, null)],
        [field.schedule(row.due_date, row.due_time)],
      ),
    );
  }

  bulkMove(ids: readonly string[], area: string | null, project: string | null) {
    return this.bulk(ids, (row) =>
      this.writes.update(
        row.id,
        [field.home(area, project)],
        [field.home(row.area, row.project?.id ?? null)],
      ),
    );
  }

  bulkOwner(ids: readonly string[], owner: TaskOwner, agent: TaskAgent | null) {
    return this.bulk(ids, (row) => this.writes.update(row.id, [field.owner(owner, agent)]));
  }

  bulkTrash(ids: readonly string[]) {
    return this.bulk(ids, (row) =>
      this.writes.run(row.id, { kind: "trash", id: row.id, expected_revision: row.revision }),
    );
  }

  /** Applies a picker's choice to one row, or to every marked row. Opening the task or a
   *  calendar is the surface's to do, so those come back to it. */
  choose(
    row: TaskRow,
    choice: Choice,
    ids: readonly string[] = [row.id],
  ): "open" | "pick-day" | null {
    const many = ids.length > 1;
    switch (choice.kind) {
      case "open":
      case "pick-day":
        return choice.kind;
      case "state":
        this.setState(row, choice.state);
        break;
      case "priority":
        if (many)
          void this.bulk(ids, (one) =>
            this.writes.update(one.id, [field.priority(choice.priority)]),
          );
        else this.priority(row, choice.priority);
        break;
      case "day":
        if (many) void this.bulkSchedule(ids, choice.date);
        else this.schedule(row, choice.date, choice.date === row.due_date ? row.due_time : null);
        break;
      case "home":
        if (many) void this.bulkMove(ids, choice.area, choice.project);
        else this.move(row, choice.area, choice.project);
        break;
      case "owner": {
        const agent = choice.agent ? agentOf(choice.agent) : null;
        if (many) void this.bulkOwner(ids, choice.owner, agent);
        else this.owner(row, choice.owner, agent);
        break;
      }
      case "delete":
        if (many) void this.bulkTrash(ids);
        else void this.trash(row);
        break;
      case "restore":
        void this.restore(row);
        break;
      case "start":
        void this.startAgent(row);
        break;
      case "stop":
        void this.stopAgent(row);
        break;
    }
    return null;
  }

  /** Files a typed line as a task. Rust reads it once more and gives it its home; what
   *  it was filed under is said, with an undo that moves it to the trash. */
  async capture(text: string, context: CaptureContext): Promise<Outcome> {
    const outcome = await captureTask(this.profile, text, context, today());
    const record =
      outcome.kind === "applied"
        ? outcome.record
        : outcome.kind === "created"
          ? outcome.records[0]
          : null;
    if (record) {
      const content = record.draft.content;
      const task = content.kind === "task" ? content : null;
      const where = task?.project
        ? this.names.project(task.project)
        : task?.area
          ? this.names.area(task.area)
          : m.tasks_place_inbox();
      this.#settle(
        outcome,
        m.tasks_notice_added({ place: where ?? m.tasks_place_inbox() }),
        () =>
          this.writes.run(record.id, {
            kind: "trash",
            id: record.id,
            expected_revision: record.revision,
          }),
        () => {},
      );
    } else if (outcome.kind === "pending")
      this.notice = { kind: "pending", text: m.tasks_pending() };
    return outcome;
  }

  /** One project write against the revision shown. */
  async updateProject(
    project: Project,
    set: ProjectField[],
    done: string | null = null,
  ): Promise<Outcome> {
    const outcome = await this.writes.run(project.id, {
      kind: "update_project",
      id: project.id,
      expected_revision: project.revision,
      set,
    });
    this.#settle(outcome, done, null, () => void this.updateProject(project, set, done));
    return outcome;
  }

  async createProject(area: string, title: string): Promise<Outcome> {
    const outcome = await this.writes.run(`project:${area}`, {
      kind: "create_project",
      draft: { area, title, goal: "", state: "active", start: null, target: null, sort_key: null },
    });
    this.#settle(outcome, null, null, () => void this.createProject(area, title));
    if (outcome.kind === "project") this.go({ kind: "project", project: outcome.project.id });
    return outcome;
  }

  /** A typed write from the detail, settled the same way as the list's. */
  run(id: string, request: Intent): Promise<Outcome> {
    return this.writes.run(id, request).then((outcome) => {
      if (landed(outcome)) this.refresh();
      return outcome;
    });
  }
}

export type { Outcome };
