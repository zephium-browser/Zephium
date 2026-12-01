/**
 * Which search Home draws open: one at a time. Today's newest opens of itself;
 * one the person opened, or native showed, takes its place until a newer
 * search arrives or they open another.
 */
export class Front {
  /** The newest search, open because it is the newest. */
  auto = $state<string | null>(null);
  /** The search the person opened, or native showed. */
  manual = $state<string | null>(null);
  /** The search the view last went to, counted so the same one can be asked for again. */
  centre = $state.raw<{ search: string; serial: number; fresh?: boolean } | null>(null);
  /** Counted each time the person asks for the desk as it rests. */
  rested = $state(0);
  private newest: string | null | undefined = undefined;
  private serial = 0;

  /** Where the keyboard and the first view go. */
  lead = $derived(this.manual ?? this.auto);
  open = $derived(this.lead === null ? [] : [this.lead]);

  reset() {
    this.newest = undefined;
    this.auto = null;
    this.manual = null;
    this.centre = null;
    this.rested = 0;
  }

  /** The newest search as native lists it now; `held` names every search still drawn. */
  follow(newest: string | null, held: ReadonlySet<string>) {
    if (this.manual !== null && !held.has(this.manual)) this.manual = null;
    if (newest === this.newest) {
      if (this.auto !== null && !held.has(this.auto)) this.auto = newest;
      return false;
    }
    const first = this.newest === undefined;
    this.newest = newest;
    // The day turning over leaves the search in front where it is.
    if (newest === null && this.auto !== null && held.has(this.auto)) return false;
    this.auto = newest;
    // Asking something new is the person's latest word on what is in front.
    if (!first) this.manual = null;
    return !first && newest !== null;
  }

  /** The person opened a search: it is the one open. */
  choose(search: string) {
    this.manual = search === this.auto ? null : search;
  }

  /** The person asked for the desk itself: nothing they opened stays open. */
  rest() {
    this.manual = null;
    this.rested++;
  }

  /** Native asked for a search to be shown: open it and go to it. */
  show(search: string, fresh = false) {
    this.choose(search);
    this.centre = { search, serial: ++this.serial, ...(fresh ? { fresh } : {}) };
  }
}
