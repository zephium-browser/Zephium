import { SvelteSet } from "svelte/reactivity";

/**
 * The row the keyboard is on, and the rows marked for one action together. Both are
 * ids, so a list read again keeps them where their rows still are.
 */
export class Selection {
  active = $state<string | null>(null);
  readonly marked = new SvelteSet<string>();
  #anchor: string | null = null;

  /** Moves the keyboard by `delta` rows, stopping at the ends. */
  move(ids: readonly string[], delta: number): string | null {
    if (!ids.length) return (this.active = null);
    const at = this.active === null ? -1 : ids.indexOf(this.active);
    const next = at < 0 ? (delta > 0 ? 0 : ids.length - 1) : at + delta;
    this.active = ids[Math.max(0, Math.min(ids.length - 1, next))] ?? null;
    return this.active;
  }

  set(id: string | null) {
    this.active = id;
  }

  toggle(id: string) {
    this.active = id;
    this.#anchor = id;
    if (this.marked.has(id)) this.marked.delete(id);
    else this.marked.add(id);
  }

  /** Marks every row from the last one marked to `id`, inclusive. */
  range(ids: readonly string[], id: string) {
    const from = ids.indexOf(this.#anchor ?? this.active ?? id);
    const to = ids.indexOf(id);
    this.active = id;
    if (to < 0) return;
    const [low, high] = from < 0 ? [to, to] : [Math.min(from, to), Math.max(from, to)];
    for (const one of ids.slice(low, high + 1)) this.marked.add(one);
  }

  clear() {
    this.marked.clear();
    this.#anchor = null;
  }

  /** Forgets rows the list no longer has, keeping the keyboard near where it was. */
  prune(ids: readonly string[], previous: readonly string[] = []) {
    const present = (id: string) => ids.includes(id);
    for (const id of [...this.marked]) if (!present(id)) this.marked.delete(id);
    if (this.active === null || present(this.active)) return;
    const at = previous.indexOf(this.active);
    const after = previous.slice(at + 1).find(present);
    const before = previous.slice(0, Math.max(0, at)).findLast(present);
    this.active = after ?? before ?? null;
  }

  /** What an action applies to: the marked rows, or else the one the keyboard is on. */
  targets(): string[] {
    if (this.marked.size) return [...this.marked];
    return this.active === null ? [] : [this.active];
  }
}
