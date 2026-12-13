import type {
  BookmarkCall,
  BookmarkCrumb,
  BookmarkError,
  BookmarkResponse,
  BookmarkView,
} from "$shared/ipc/bindings";
import { commands } from "$shared/ipc/bindings";
import { observe } from "$shared/lib/observe";

type ReadCall = Extract<BookmarkCall, { kind: "list" | "search" | "reveal" }>;
// Leave room for the eight-second native deadline.
const RESPONSE_DEADLINE_MS = 9000;

function validRows(rows: BookmarkCrumb[]) {
  return (
    Array.isArray(rows) &&
    rows.every(
      (row) => typeof row?.id === "string" && row.id !== "" && typeof row.title === "string",
    ) &&
    new Set(rows.map((row) => row.id)).size === rows.length
  );
}

function validItems(items: BookmarkView[]) {
  return (
    validRows(items) &&
    items.every(
      ({ url, icon, children, parent }) =>
        (url === null || (typeof url === "string" && url !== "")) &&
        (icon === null ||
          (typeof icon?.origin === "string" && typeof icon.revision === "string")) &&
        Number.isSafeInteger(children) &&
        children >= 0 &&
        (parent === null || (typeof parent === "string" && parent !== "")),
    )
  );
}

function matches(call: BookmarkCall, response: BookmarkResponse) {
  if (response.kind === "error") return true;
  if (call.kind === "search") return response.kind === "results" && validItems(response.items);
  if (call.kind === "list" || call.kind === "reveal")
    return (
      response.kind === "listing" &&
      (call.kind !== "list" || response.folder === call.folder) &&
      (response.folder === null ||
        (typeof response.folder === "string" && response.folder !== "")) &&
      validRows(response.path) &&
      validItems(response.items)
    );
  return response.kind === "saved";
}

const SEARCH_DEBOUNCE_MS = 160;
/** Native bounds a search query by its UTF-8 length (MAX_QUERY_BYTES). */
const MAX_QUERY_BYTES = 512;
/** An index past any folder's end: native places the bookmark last. */
const APPEND = 0xffff_ffff;

/** Cuts `value` to the byte bound native enforces, keeping whole characters. */
function clipQuery(value: string): string {
  const encoder = new TextEncoder();
  let bytes = 0;
  let kept = "";
  for (const char of value) {
    const size = encoder.encode(char).length;
    if (bytes + size > MAX_QUERY_BYTES) break;
    bytes += size;
    kept += char;
  }
  return kept;
}

/** One profile's Bookmarks panel: the folder in view, or search results, and
 *  the writes made from it. Native owns the tree; every change is read back. */
export class BookmarksSession {
  readonly profile: string;

  folder = $state<string | null>(null);
  path = $state.raw<BookmarkCrumb[]>([]);
  items = $state.raw<BookmarkView[]>([]);
  query = $state("");
  loading = $state(false);
  error = $state<BookmarkError | null>(null);
  /** The bookmark just added or revealed, drawn apart until it is used. */
  highlighted = $state<string | null>(null);

  private reads = 0;
  private readonly lifetime = new AbortController();
  private failedRead: ReadCall | null = null;
  /** Writes native has answered; a read begun after one already shows it. */
  private settled = 0;
  private refreshPending = false;
  private searchTimer: ReturnType<typeof setTimeout> | undefined;

  constructor(profile: string) {
    this.profile = profile;
  }

  get searching() {
    return this.query.trim() !== "";
  }

  get empty() {
    return !this.loading && this.error === null && this.items.length === 0;
  }

  private async call(call: BookmarkCall): Promise<BookmarkResponse> {
    try {
      if (this.lifetime.signal.aborted) return { kind: "error", error: "unavailable" };
      const result = await observe(
        commands.bookmarkCall(this.profile, call),
        RESPONSE_DEADLINE_MS,
        this.lifetime.signal,
      );
      return result.state === "received" && result.value && matches(call, result.value)
        ? result.value
        : { kind: "error", error: "unavailable" };
    } catch {
      return { kind: "error", error: "unavailable" };
    }
  }

  /** Retry a read only. A timed-out write may already have reached the store. */
  retry() {
    if (this.loading || this.lifetime.signal.aborted) return;
    return this.failedRead ? this.read(this.failedRead) : this.refresh();
  }

  /** Applies a listing or results, unless a newer read has started since. */
  private async read(call: ReadCall) {
    const read = ++this.reads;
    // What this read can already show: a write answered before it began is in
    // native, so its reply needs no refresh.
    const basis = this.settled;
    this.loading = true;
    const response = await this.call(call);
    if (read !== this.reads) return;
    this.loading = false;
    this.failedRead = null;
    if (response.kind === "listing") {
      this.error = null;
      this.folder = response.folder;
      this.path = response.path;
      this.items = response.items;
    } else if (response.kind === "results") {
      this.error = null;
      this.items = response.items;
    } else if (response.kind === "error") {
      if (response.error === "missing") {
        // A folder removed elsewhere reads as missing, and so does a bookmark
        // deleted before it could be revealed. Fall back to the top level.
        if (call.kind === "reveal") this.highlighted = null;
        if (call.kind === "reveal" || (call.kind === "list" && call.folder !== null)) {
          void this.open(null);
          return;
        }
      }
      this.failedRead = call;
      this.error = response.error === "capacity" ? "capacity" : "unavailable";
    }
    if (this.refreshPending) {
      this.refreshPending = false;
      // The read that landed covers every write it began after; an older read
      // is refreshed so the settled write still shows.
      if (!this.failedRead && basis !== this.settled) await this.refresh();
    }
  }

  /** The first view: a search already in the field seeds its request, so the
   *  panel never shows the unfiltered list first. */
  start(query: string) {
    const initial = clipQuery(query);
    if (!initial.trim()) return this.open(null);
    clearTimeout(this.searchTimer);
    this.query = initial;
    return this.read({ kind: "search", query: this.query });
  }

  open(folder: string | null) {
    clearTimeout(this.searchTimer);
    this.query = "";
    return this.read({ kind: "list", folder });
  }

  /** Shows `id` where it lives and draws it apart. */
  async reveal(id: string) {
    clearTimeout(this.searchTimer);
    this.query = "";
    this.highlighted = id;
    await this.read({ kind: "reveal", id });
  }

  search(value: string) {
    this.reads += 1;
    this.failedRead = null;
    this.query = clipQuery(value);
    clearTimeout(this.searchTimer);
    if (!this.searching) {
      void this.read({ kind: "list", folder: this.folder });
      return;
    }
    const query = this.query;
    this.searchTimer = setTimeout(
      () => void this.read({ kind: "search", query }),
      SEARCH_DEBOUNCE_MS,
    );
  }

  private refresh() {
    // This read is the one a paused search would make: its query goes out once.
    clearTimeout(this.searchTimer);
    return this.searching
      ? this.read({ kind: "search", query: this.query })
      : this.read({ kind: "list", folder: this.folder });
  }

  /** A write either applies and the view is read again, or reports why not. */
  private async write(call: BookmarkCall): Promise<string | null | false> {
    const response = await this.call(call);
    if (response.kind === "error") {
      this.error = response.error;
      return false;
    }
    this.settled += 1;
    // A pending navigation still owns the next view; refresh its destination.
    if (this.loading) this.refreshPending = true;
    else await this.refresh();
    return response.kind === "saved" ? response.id : null;
  }

  rename(id: string, title: string) {
    return this.write({ kind: "rename", id, title });
  }

  remove(id: string) {
    if (this.highlighted === id) this.highlighted = null;
    return this.write({ kind: "remove", id });
  }

  async addFolder(title: string) {
    const id = await this.write({ kind: "add_folder", parent: this.folder, title });
    if (typeof id === "string") this.highlighted = id;
    return id;
  }

  /** Adds a page by its address to the folder in view. Says why when the
   *  address is not one, rather than leaving the panel in an error. */
  async addLink(url: string, title: string): Promise<"added" | "invalid" | "failed"> {
    const id = await this.write({ kind: "add_link", parent: this.folder, title, url });
    if (typeof id === "string") {
      this.highlighted = id;
      return "added";
    }
    if (this.error === "invalid") {
      this.error = null;
      return "invalid";
    }
    return "failed";
  }

  /** Puts a deleted link back in its folder, at its old place when known. */
  async restore(item: { title: string; url: string; parent: string | null }, index: number | null) {
    const id = await this.write({
      kind: "add_link",
      parent: item.parent,
      title: item.title,
      url: item.url,
    });
    if (typeof id !== "string") return false;
    if (index !== null) await this.move(id, item.parent, index);
    this.highlighted = id;
    return true;
  }

  /** Moves `id` among the folder in view, before the bookmark at `at`. */
  reorder(id: string, at: number) {
    const from = this.items.findIndex((item) => item.id === id);
    if (from < 0) return Promise.resolve(null);
    // Native places it among its siblings with itself taken out.
    const index = from < at ? at - 1 : at;
    if (index === from) return Promise.resolve(null);
    return this.move(id, this.folder, index);
  }

  /** Moves `id` to the end of `folder`. */
  file(id: string, folder: string | null) {
    if (id === folder || folder === this.folder) return Promise.resolve(null);
    return this.move(id, folder, APPEND);
  }

  move(id: string, parent: string | null, index: number) {
    return this.write({ kind: "move", id, parent, index });
  }

  stop() {
    this.reads += 1;
    this.lifetime.abort();
    this.failedRead = null;
    this.refreshPending = false;
    clearTimeout(this.searchTimer);
  }
}
