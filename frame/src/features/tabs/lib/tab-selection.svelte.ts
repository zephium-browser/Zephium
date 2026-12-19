import type { TabView } from "$shared/ipc/bindings";
import {
  emptySelection,
  plainSelection,
  pruneSelection,
  rangeSelection,
  toggleSelection,
} from "./tab-selection";

/** Owned by the mounted sidebar, never persisted or mirrored into the domain. */
export class TabSelection {
  value = $state.raw(emptySelection());
  #scope: string | undefined;
  #pending = $state<symbol>();

  get busy() {
    return this.#pending !== undefined;
  }

  beginBatch() {
    if (this.busy) return;
    const token = Symbol();
    this.#pending = token;
    const current = () => this.#pending === token;
    return {
      current,
      finish: () => {
        if (current()) this.#pending = undefined;
      },
    };
  }

  // Removing the last selected row can be the result of the action itself.
  // Only leaving the space or sidebar retires an in-flight batch.
  leave() {
    this.#pending = undefined;
    this.clear();
  }

  clear() {
    this.value = emptySelection();
  }

  plain(id: string) {
    this.value = plainSelection(id);
  }

  toggle(id: string, active: string | null) {
    this.value = toggleSelection(this.value, id, active);
  }

  range(id: string, active: string | null, order: readonly string[]) {
    this.value = rangeSelection(this.value, id, active, order);
  }

  reconcile(scope: string, order: readonly string[], open: readonly TabView[]) {
    if (scope !== this.#scope) this.leave();
    this.#scope = scope;
    this.value = pruneSelection(this.value, order, open);
  }
}
