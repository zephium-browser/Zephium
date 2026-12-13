import { SvelteSet } from "svelte/reactivity";
import { commands } from "$shared/ipc/bindings";
import type { ZoomCall, ZoomLevelView } from "$shared/ipc/bindings";
import { observe } from "$shared/lib/observe";

const TIMEOUT = 8000;

/** The sites a profile has zoomed, as Rust keeps them. A change shows only
 *  once Rust answers with the list it now holds. */
export class ZoomLevelsSession {
  levels = $state.raw<ZoomLevelView[]>([]);
  loaded = $state(false);
  failure = $state<"load" | "reset" | null>(null);
  busy = $state(false);
  private lifetime = new AbortController();

  constructor(readonly profile: string) {}

  get unavailable() {
    return this.failure !== null;
  }

  load() {
    return this.run({ kind: "levels" });
  }

  /** The site shows at the default zoom again. */
  forget(site: string) {
    return this.run({ kind: "forget", site });
  }

  forgetAll() {
    return this.run({ kind: "forget_all" });
  }

  dispose() {
    this.lifetime.abort();
  }

  private async read(call: ZoomCall) {
    const { signal } = this.lifetime;
    const answer = await observe(
      Promise.resolve().then(() => (signal.aborted ? null : commands.zoomCall(this.profile, call))),
      TIMEOUT,
      signal,
    );
    if (answer.state !== "received" || answer.value?.kind !== "levels") return null;
    const { levels } = answer.value;
    if (!Array.isArray(levels)) return null;
    const sites = new SvelteSet<string>();
    for (const row of levels) {
      if (
        !row ||
        typeof row.site !== "string" ||
        !row.site ||
        sites.has(row.site) ||
        !Number.isInteger(row.percent) ||
        row.percent <= 0
      )
        return null;
      sites.add(row.site);
    }
    return levels;
  }

  private async run(call: ZoomCall) {
    const { signal } = this.lifetime;
    if (signal.aborted || this.busy) return false;
    this.busy = true;
    try {
      const result = await this.read(call);
      if (signal.aborted) return false;
      // Reset all may have changed only some sites. Read back once, never replay the reset.
      const current =
        result ?? (call.kind === "levels" ? null : await this.read({ kind: "levels" }));
      if (signal.aborted) return false;
      if (current !== null) {
        this.levels = current;
        this.loaded = true;
      }
      this.failure = current === null ? "load" : result === null ? "reset" : null;
      return result !== null;
    } finally {
      this.busy = false;
    }
  }
}
