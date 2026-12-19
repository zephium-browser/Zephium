import { commands } from "$shared/ipc/bindings";
import { SvelteMap, SvelteSet } from "svelte/reactivity";
import type {
  DownloadCall,
  DownloadCleanup,
  DownloadError,
  DownloadPreferences,
  DownloadView,
} from "$shared/ipc/bindings";
import { events } from "$shared/ipc/native-events";
import { observe } from "$shared/lib/observe";

const TERMINAL = new Set(["completed", "cancelled", "interrupted", "failed"]);
const MAX_HISTORY_ENTRIES = 2000;

/** Ids are opaque ULIDs: order them as the native store does, by code unit.
 *  A locale collation reorders some letters (Lithuanian puts Y before J), which
 *  would both misorder the list and move the load-more cursor off its rows. */
const compareIds = (a: string, b: string) => (a < b ? -1 : a > b ? 1 : 0);

/** Whether a download has stopped for good, so it may be forgotten. */
export function finished(entry: DownloadView): boolean {
  return TERMINAL.has(entry.state);
}

/** Profile-bound projection. Native owns transfers, paths and durable history. */
export class DownloadSession {
  readonly profile: string;
  entries = $state.raw<DownloadView[]>([]);
  preferences = $state.raw<DownloadPreferences | null>(null);
  supported = $state(true);
  hasSnapshot = $state(false);
  cleanup = $state.raw<DownloadCleanup>({ running: false, error: null });
  siteDownloadsRequireConfirmation = $state(false);
  loading = $state(false);
  busy = $state(false);
  next = $state<string | null>(null);
  private requestError = $state<DownloadError | null>(null);
  private updateError = $state<DownloadError | null>(null);
  private generation = 0;
  private active = false;
  private stopListening: (() => void) | null = null;
  private reads = new AbortController();
  private retryMore = false;
  private refreshAgain = false;
  private reconcileAgain = false;
  private updating = false;
  private updateAgain = false;
  private removedDuringLoad = new SvelteSet<string>();
  private cleanupUpdatedDuringLoad = false;
  private updatedDuringLoad = new SvelteSet<string>();

  constructor(profile: string) {
    this.profile = profile;
  }

  get error() {
    return this.requestError ?? this.updateError;
  }

  get canLoadMore() {
    return Boolean(this.next) && this.entries.length < MAX_HISTORY_ENTRIES;
  }

  async start(initial = true) {
    if (this.active) return;
    this.active = true;
    const generation = ++this.generation;
    try {
      const stop = await events.downloadsChanged.listen(({ payload }) => {
        if (!this.active || generation !== this.generation || payload.profile !== this.profile)
          return;
        void this.refresh();
      });
      if (!this.active || generation !== this.generation) {
        stop();
        return;
      }
      this.stopListening = stop;
      if (initial) await this.reload();
      else await this.refresh(); // Bounded native snapshot; no history read or idle polling.
    } catch {
      if (generation === this.generation) {
        this.active = false;
        this.requestError = "unavailable";
      }
    }
  }

  async retry() {
    if (!this.active) return this.start();
    if (!this.requestError && this.updateError) return this.reconcileHistory();
    if (this.loading) return;
    if (this.retryMore && !this.canLoadMore) {
      // A live update filled the last slot. Keep the cursor for when space opens up.
      this.retryMore = false;
      this.requestError = null;
      return;
    }
    await this.reload(this.retryMore);
  }

  stop() {
    this.hasSnapshot = false;
    this.active = false;
    this.generation++;
    this.stopListening?.();
    this.stopListening = null;
    this.entries = [];
    this.requestError = null;
    this.updateError = null;
    this.cleanup = { running: false, error: null };
    this.cleanupUpdatedDuringLoad = false;
    this.removedDuringLoad.clear();
    this.updatedDuringLoad.clear();
    this.next = null;
    this.reads.abort();
    this.reads = new AbortController();
    this.retryMore = false;
    this.loading = false;
    this.refreshAgain = false;
    this.reconcileAgain = false;
    this.updating = false;
    this.updateAgain = false;
    this.busy = false;
  }

  async refresh() {
    if (this.updating) {
      this.updateAgain = true;
      return;
    }
    const generation = this.generation;
    this.updating = true;
    try {
      const response = await commands.downloadCall(this.profile, { kind: "updates" });
      if (generation !== this.generation) return;
      if (response.kind === "updates") {
        this.hasSnapshot = true;
        this.cleanup = response.cleanup;
        if (this.loading) this.cleanupUpdatedDuringLoad = true;
        const records = new SvelteMap(this.entries.map((entry) => [entry.id, entry]));
        for (const entry of response.entries) {
          if (this.loading) this.updatedDuringLoad.add(entry.id);
          const old = records.get(entry.id);
          if (!old || entry.revision > old.revision) records.set(entry.id, entry);
        }
        for (const id of response.removed) {
          records.delete(id);
          if (this.loading) this.removedDuringLoad.add(id);
        }
        const merged = [...records.values()].sort((a, b) => compareIds(b.id, a.id));
        this.entries = merged.slice(0, MAX_HISTORY_ENTRIES);
        const oldestRetained = this.entries.at(-1)?.id;
        // A live update can push the oldest loaded rows out. The native cursor
        // is exclusive, so resume at the oldest kept row to still reach them.
        if (
          merged.length > MAX_HISTORY_ENTRIES &&
          oldestRetained &&
          (!this.next || compareIds(oldestRetained, this.next) > 0)
        ) {
          this.next = oldestRetained;
        }
        this.updateError = null;
      } else if (response.kind === "error") {
        this.updateError = response.error;
      }
    } catch {
      if (generation === this.generation) this.updateError = "unavailable";
    } finally {
      if (generation === this.generation) {
        this.updating = false;
        if (this.updateAgain && this.active) {
          this.updateAgain = false;
          void this.refresh();
        }
      }
    }
  }

  private finishHistoryLoad() {
    this.loading = false;
    this.removedDuringLoad.clear();
    this.updatedDuringLoad.clear();
    this.cleanupUpdatedDuringLoad = false;
    if (!this.active) return;
    if (this.refreshAgain) {
      this.refreshAgain = false;
      void this.reload();
    } else if (this.reconcileAgain) {
      this.reconcileAgain = false;
      void this.reconcileHistory();
    }
  }

  // Native gives these reads 15 seconds. Bound a lost transport reply too,
  // without timing out the interactive folder picker or replaying a write.
  private async read(call: Extract<DownloadCall, { kind: "list" | "preferences" }>) {
    const reply = await observe(
      commands.downloadCall(this.profile, call),
      16_000,
      this.reads.signal,
    );
    const value = reply.state === "received" ? reply.value : null;
    if (value?.kind === "error" && value.error && value.error !== "cancelled") return value;
    if (value?.kind === "page" && call.kind === "list" && Array.isArray(value.entries))
      return value;
    if (
      value?.kind === "preferences" &&
      call.kind === "preferences" &&
      typeof value.preferences?.ask_destination === "boolean" &&
      (value.preferences.directory === null || typeof value.preferences.directory === "string")
    )
      return value;
    return { kind: "error", error: "unavailable" } as const;
  }

  private async reconcileHistory() {
    if (this.loading) {
      this.reconcileAgain = true;
      return;
    }
    const generation = this.generation;
    const oldest = this.entries.at(-1)?.id;
    const loaded = new SvelteSet(this.entries.map((entry) => entry.id));
    const records = new SvelteMap<string, DownloadView>();
    let before: string | null = null;
    this.loading = true;
    try {
      // Live removals are bounded. Re-read through the oldest loaded row to find missed deletions.
      do {
        const response = await this.read({
          kind: "list",
          before,
          limit: 50,
        });
        if (generation !== this.generation) return;
        if (response.kind !== "page") {
          this.updateError = response.kind === "error" ? response.error : "unavailable";
          return;
        }
        this.supported = response.supported;
        if (!this.cleanupUpdatedDuringLoad) this.cleanup = response.cleanup;
        for (const entry of response.entries) records.set(entry.id, entry);
        before = response.next;
      } while (before && oldest && before > oldest && records.size < MAX_HISTORY_ENTRIES);

      for (const entry of this.entries) {
        const read = records.get(entry.id);
        const added = !loaded.has(entry.id) && this.updatedDuringLoad.has(entry.id);
        if (read ? entry.revision > read.revision : added) records.set(entry.id, entry);
      }
      for (const id of this.removedDuringLoad) records.delete(id);
      const merged = [...records.values()].sort((a, b) => compareIds(b.id, a.id));
      this.entries = merged.slice(0, MAX_HISTORY_ENTRIES);
      const oldestRetained = this.entries.at(-1)?.id;
      this.next =
        merged.length > MAX_HISTORY_ENTRIES &&
        oldestRetained &&
        (!before || oldestRetained > before)
          ? oldestRetained
          : before;
      await this.refresh();
    } catch {
      if (generation === this.generation) this.updateError = "unavailable";
    } finally {
      if (generation === this.generation) this.finishHistoryLoad();
    }
  }

  async reload(more = false) {
    if (this.loading) {
      this.refreshAgain = true;
      return;
    }
    if (more && !this.canLoadMore) return;
    const generation = this.generation;
    this.loading = true;
    try {
      const response = await this.read({
        kind: "list",
        before: more ? this.next : null,
        limit: 50,
      });
      if (generation !== this.generation) return;
      if (response.kind === "page") {
        this.supported = response.supported;
        if (!this.cleanupUpdatedDuringLoad) this.cleanup = response.cleanup;
        const entries = response.entries
          .filter((entry) => !this.removedDuringLoad.has(entry.id))
          .map((entry) => {
            const current = this.entries.find((old) => old.id === entry.id);
            return current && current.revision > entry.revision ? current : entry;
          });
        const merged = more
          ? [
              ...this.entries.map(
                (current) => entries.find((entry) => entry.id === current.id) ?? current,
              ),
              ...entries.filter((entry) => !this.entries.some((old) => old.id === entry.id)),
            ]
          : [
              ...entries,
              ...this.entries.filter(
                (entry) =>
                  this.updatedDuringLoad.has(entry.id) &&
                  !this.removedDuringLoad.has(entry.id) &&
                  !entries.some((old) => old.id === entry.id),
              ),
            ];
        merged.sort((a, b) => compareIds(b.id, a.id));
        this.entries = merged.slice(0, MAX_HISTORY_ENTRIES);
        this.next = response.next;
        if (merged.length > MAX_HISTORY_ENTRIES) {
          const oldestRetained = this.entries.at(-1)?.id;
          // The native cursor is exclusive. Resume before the retained boundary if the page was trimmed.
          if (oldestRetained && (!this.next || compareIds(oldestRetained, this.next) > 0)) {
            this.next = oldestRetained;
          }
        }
        this.retryMore = false;
        this.requestError = null;
      } else {
        this.retryMore = more;
        this.requestError = response.kind === "error" ? response.error : "unavailable";
      }
    } catch {
      if (generation === this.generation) {
        this.retryMore = more;
        this.requestError = "unavailable";
      }
    } finally {
      if (generation === this.generation) this.finishHistoryLoad();
    }
  }

  /** Where the system grants folder access, for a refused destination. */
  openAccessSettings() {
    void commands.downloadOpenAccessSettings().catch(() => undefined);
  }

  async perform(call: DownloadCall) {
    if (this.busy) return;
    const generation = this.generation;
    this.busy = true;
    this.retryMore = false;
    if (call.kind !== "preferences") this.requestError = null;
    try {
      const response =
        call.kind === "preferences"
          ? await this.read(call)
          : await commands.downloadCall(this.profile, call);
      if (generation !== this.generation) return;
      if (response.kind === "error") {
        if (response.error !== "cancelled") this.requestError = response.error;
      } else if (response.kind === "preferences") {
        this.requestError = null;
        this.preferences = response.preferences;
        this.siteDownloadsRequireConfirmation = response.site_downloads_require_confirmation;
        this.supported = response.supported;
      } else if (call.kind === "retry_cleanup") {
        await this.refresh();
      } else if (call.kind === "clear") {
        this.entries = this.entries.filter((entry) => !finished(entry));
        await this.reload();
      } else if (
        call.kind === "forget" ||
        call.kind === "cancel" ||
        call.kind === "resume" ||
        call.kind === "pause" ||
        call.kind === "keep" ||
        call.kind === "discard"
      ) {
        await this.reload();
      }
    } catch {
      if (generation === this.generation) this.requestError = "unavailable";
    } finally {
      if (generation === this.generation) this.busy = false;
    }
  }
}
