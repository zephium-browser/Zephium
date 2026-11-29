import type { ActivityEntry_Serialize as ActivityEntry } from "$shared/ipc/bindings";
import { events } from "$shared/ipc/native-events";
import { readActivity, readDetail, type Refusal, type TaskDetail } from "./transport";
import { coalesce, watchSystem } from "./system";
import { joinEntries } from "./join";

const ACTIVITY_PAGE = 50;

/**
 * One opened task as Rust tells it: its row, notes, links, desks, sessions and the latest
 * activity, read again when native says tasks or GitHub changed. `gone` is a task that was
 * deleted or never was. Older activity pages in on request and is kept across refreshes.
 */
export class TaskDetailSession {
  readonly profile: string;
  readonly id: string;
  detail = $state.raw<TaskDetail | null>(null);
  state = $state<"loading" | "ready" | "gone" | "error">("loading");
  error = $state<Refusal | null>(null);
  /** Every entry read, newest first as Rust pages them. */
  #history = $state.raw<ActivityEntry[]>([]);
  #paged = false;
  #before = $state<string | null>(null);
  #generation = 0;
  #stops: (() => void)[] = [];
  #active = false;
  #paging = false;
  #refresh = coalesce(() => this.#read());

  constructor(profile: string, id: string) {
    this.profile = profile;
    this.id = id;
  }

  /** Every entry known, oldest first: the newest sits at the bottom. */
  activity: ActivityEntry[] = $derived([...this.#history].reverse());
  get moreActivity(): boolean {
    return this.#before !== null;
  }

  async start(): Promise<void> {
    if (this.#active) return;
    this.#active = true;
    const stops = await Promise.all([
      watchSystem(this.profile, ["tasks", "github"], () => void this.refresh()),
      events.resourceChanged.listen(({ payload }) => {
        if (payload?.profile === this.profile && payload.id === this.id) void this.refresh();
      }),
    ]);
    if (!this.#active) {
      for (const stop of stops) stop();
      return;
    }
    this.#stops = stops;
    await this.refresh();
  }

  refresh(): Promise<void> {
    return this.#active ? this.#refresh() : Promise.resolve();
  }

  async #read() {
    const generation = ++this.#generation;
    const read = await readDetail(this.profile, this.id);
    if (generation !== this.#generation || !this.#active) return;
    if (!read.ok) {
      if (read.error === "not_found") {
        this.detail = null;
        this.state = "gone";
      } else if (this.detail === null) this.state = "error";
      this.error = read.error;
      return;
    }
    this.error = null;
    this.detail = read.value;
    this.state = "ready";
    const latest = read.value.activity;
    // Until older pages are read the detail's own page is the history and its cursor; after,
    // the newest page joins what was read, so an entry pushed out of it leaves no gap.
    if (!this.#paged) {
      this.#history = latest.entries;
      this.#before = latest.before;
    } else this.#history = joinEntries(latest.entries, this.#history);
  }

  async loadOlderActivity(): Promise<void> {
    const before = this.#before;
    if (!this.#active || before === null || this.#paging) return;
    this.#paging = true;
    const generation = this.#generation;
    const page = await readActivity(this.profile, this.id, before, ACTIVITY_PAGE);
    this.#paging = false;
    if (!this.#active || generation !== this.#generation) return;
    if (!page.ok) {
      this.error = page.error;
      return;
    }
    this.#paged = true;
    this.#history = joinEntries(this.#history, page.value.entries);
    this.#before = page.value.before;
  }

  dispose() {
    this.#active = false;
    this.#generation++;
    for (const stop of this.#stops) stop();
    this.#stops = [];
  }
}
