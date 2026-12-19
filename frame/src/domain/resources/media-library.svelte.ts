import type { ResourceSummary } from "$shared/ipc/bindings";
import { pause } from "$shared/lib/observe";
import { MAX_LISTED, mergePage } from "./resource-model";
import { resourceCall } from "./transport";

const PAGE_SIZE = 100;

/** Documents and pictures share one native cursor. Filter by kind only after paging. */
export class MediaLibrary {
  items = $state.raw<ResourceSummary[]>([]);
  next = $state<string | null>(null);
  loading = $state(false);
  failure = $state<"refresh" | "more" | null>(null);
  query = $state("");
  #read?: AbortController;

  constructor(readonly profile: string) {}

  get full() {
    return this.items.length >= MAX_LISTED;
  }

  search(value: string) {
    this.query = value;
    this.items = [];
    this.next = null;
    return this.#load(false, true);
  }

  reload() {
    return this.#load(false);
  }

  more() {
    if (!this.next || this.loading || this.full) return;
    return this.#load(true);
  }

  dispose() {
    this.#read?.abort();
  }

  async #load(more: boolean, debounce = false) {
    this.#read?.abort();
    this.#read = new AbortController();
    const { signal } = this.#read;
    this.loading = true;
    this.failure = null;
    const search = this.query.trim();
    let after = more ? this.next : null;
    let items = more ? this.items : [];
    // A media change refreshes the portion already on screen, not just its first page.
    const pages = more ? 1 : Math.max(1, Math.ceil(this.items.length / PAGE_SIZE));
    try {
      if (debounce) await pause(180, signal);
      for (let page = 0; page < pages; page++) {
        if (signal.aborted) return;
        const response = await resourceCall(
          this.profile,
          {
            kind: "list",
            query: {
              kind: "media",
              completed: null,
              search,
              trashed: false,
              after,
              limit: PAGE_SIZE,
            },
          },
          signal,
        );
        if (signal.aborted) return;
        if (response.kind !== "page" || (response.next && response.next === after)) {
          this.failure = more ? "more" : "refresh";
          return;
        }
        items = mergePage(items, response.items);
        after = response.next ?? null;
        if (!after) break;
      }
      this.items = items;
      this.next = after;
    } catch {
      if (!signal.aborted) this.failure = more ? "more" : "refresh";
    } finally {
      if (!signal.aborted) this.loading = false;
    }
  }
}
