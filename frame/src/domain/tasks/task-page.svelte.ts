import type {
  ResourceId,
  SpaceId,
  TaskCounts,
  TaskQuery,
  TaskRow_Serialize as TaskRow,
  TaskSection_Serialize as TaskSection,
  TaskView,
} from "$shared/ipc/bindings";
import { events } from "$shared/ipc/native-events";
import { readPage, type Refusal } from "./transport";
import { coalesce, watchSystem } from "./system";
import { localDay } from "./day";
import { joinSections } from "./join";

/** What a view asks Rust for. Sections, their order and their caps are Rust's. */
export type TaskScope = {
  view: TaskView;
  area?: SpaceId | null;
  project?: ResourceId | null;
  search?: string;
};

const PAGE_SIZE = 100;
const MAX_SEARCH = 200;

/**
 * One view of a profile's tasks: Rust's sections for a scope, paged by its cursor and read
 * again when native says tasks, projects or areas changed. Replies to an earlier scope or
 * read are dropped. Rows are projections; writes go through `TaskWrites`.
 */
export class TaskViewSession {
  readonly profile: string;
  scope = $state.raw<TaskScope>({ view: "today" });
  sections = $state.raw<TaskSection[]>([]);
  counts = $state.raw<TaskCounts | null>(null);
  loading = $state(false);
  error = $state<Refusal | null>(null);
  #next = $state<string | null>(null);
  #today: () => string;
  #generation = 0;
  #stops: (() => void)[] = [];
  #active = false;
  #disposed = false;
  #refresh = coalesce(() => this.#read());

  constructor(profile: string, scope?: TaskScope, today: () => string = localDay) {
    this.profile = profile;
    if (scope) this.scope = scope;
    this.#today = today;
  }

  rows: TaskRow[] = $derived(this.sections.flatMap((section) => section.rows));
  get more(): boolean {
    return this.#next !== null;
  }

  /** Idempotent. Listeners go in before the first read, so a change meanwhile is heard. */
  async start(): Promise<void> {
    if (this.#active || this.#disposed) return;
    this.#active = true;
    const stops = await Promise.all([
      watchSystem(this.profile, ["tasks", "projects", "areas"], () => void this.refresh()),
      events.resourceChanged.listen(({ payload }) => {
        if (payload?.profile === this.profile && payload.kind === "task") void this.refresh();
      }),
    ]);
    if (!this.#active) {
      for (const stop of stops) stop();
      return;
    }
    this.#stops = stops;
    await this.refresh();
  }

  setScope(scope: TaskScope) {
    this.scope = { ...scope, search: scope.search?.slice(0, MAX_SEARCH) };
    this.#generation++;
    this.sections = [];
    this.#next = null;
    if (this.#active) void this.refresh();
  }

  refresh(): Promise<void> {
    return this.#active ? this.#refresh() : Promise.resolve();
  }

  #query(after: string | null, limit: number): TaskQuery {
    return {
      view: this.scope.view,
      today: this.#today(),
      area: this.scope.area ?? null,
      project: this.scope.project ?? null,
      search: this.scope.search ?? "",
      after,
      limit,
    };
  }

  /** Reads the first page again, as many rows as are shown (up to a page), so a refresh
   *  does not shrink what the reader scrolled to. */
  async #read() {
    const generation = ++this.#generation;
    this.loading = true;
    const limit = Math.min(PAGE_SIZE, Math.max(PAGE_SIZE / 2, this.rows.length));
    const page = await readPage(this.profile, this.#query(null, limit));
    if (generation !== this.#generation || !this.#active) return;
    this.loading = false;
    if (!page.ok) {
      this.error = page.error;
      return;
    }
    this.error = null;
    this.sections = page.value.sections;
    this.counts = page.value.counts;
    this.#next = page.value.next;
  }

  /** The next page, joined onto the sections shown. A refresh meanwhile wins. */
  async loadMore(): Promise<void> {
    const after = this.#next;
    if (!this.#active || after === null || this.loading) return;
    const generation = ++this.#generation;
    this.loading = true;
    const page = await readPage(this.profile, this.#query(after, PAGE_SIZE));
    if (generation !== this.#generation || !this.#active) return;
    this.loading = false;
    if (!page.ok) {
      this.error = page.error;
      return;
    }
    this.error = null;
    this.sections = joinSections(this.sections, page.value.sections);
    this.counts = page.value.counts;
    this.#next = page.value.next;
  }

  /** Lets go of listeners and of what was read; a reply still on its way is dropped. */
  dispose() {
    this.#active = false;
    this.#disposed = true;
    this.#generation++;
    for (const stop of this.#stops) stop();
    this.#stops = [];
    this.sections = [];
    this.loading = false;
  }
}
