import { untrack } from "svelte";
import { tabs } from "$domain/tabs";
import * as requests from "./space-requests.svelte";
import { FRESH_LOOK } from "./space-look";

/**
 * The switcher and the editor behind it, as one flow for whichever surface
 * hosts it: the popover on the column's head, or the panel beside the rail.
 * The host says what closing means; the flow keeps what is being made or
 * edited, and takes a request a menu made before there was room for it.
 */
export class SpaceFlow {
  open = $state(false);
  /** The space being edited; null lists them. */
  editingId = $state<string | null>(null);
  /** Made a moment ago, so its name waits to be typed over. */
  fresh = $state(false);
  /** The spaces there were before one was asked for, until it appears. */
  making = $state.raw<string[] | null>(null);
  makeFailed = $state(false);
  /** The editor was opened from the list, so going back returns to it. */
  fromList = false;
  /** The row the list should take focus on when the editor steps back. */
  listFocus = $state<string | null>(null);

  spaces = $derived(tabs.spaces());
  active = $derived(tabs.activeSpace());
  editing = $derived(this.spaces.find((space) => space.id === this.editingId) ?? null);

  #release: (() => void) | null = null;
  #closed: (restore: boolean) => void;

  constructor(closed: (restore: boolean) => void = () => {}) {
    this.#closed = closed;

    $effect(() => {
      const before = this.making;
      if (!before) return;
      const made = this.spaces.find((space) => !before.includes(space.id));
      if (!made) return;
      untrack(() => {
        this.making = null;
        this.editingId = made.id;
        this.fresh = true;
        this.fromList = false;
      });
    });

    // A space deleted from under its editor leaves the flow, giving the
    // focus the editor held back to the control that opened it.
    $effect(() => {
      if (this.editingId !== null && this.editing === null && this.making === null)
        untrack(() => this.dismiss(true));
    });

    // A menu asked for this before there was room for it.
    $effect(() => {
      const request = requests.pending();
      if (!request || !this.active) return;
      untrack(() => {
        requests.take();
        // A request from the expanded column has no release of its own: the
        // one that opened the column still has to hand it back when done.
        this.#release ??= request.release;
        if (request.kind === "new") {
          this.show();
          void this.make();
        } else this.show(request.kind === "edit" ? (this.active?.id ?? null) : null);
      });
    });

    // The host that made room for this flow is gone: hand the column back.
    $effect(() => () => this.#handBack());
  }

  show(id: string | null = null) {
    this.editingId = id;
    this.fresh = false;
    this.fromList = false;
    this.listFocus = null;
    this.open = true;
  }

  edit(id: string, rename = false) {
    this.editingId = id;
    this.fresh = rename;
    this.fromList = true;
    this.listFocus = null;
  }

  dismiss(restore = false) {
    if (!this.open) return;
    this.open = false;
    this.editingId = null;
    this.making = null;
    this.makeFailed = false;
    this.listFocus = null;
    this.#handBack();
    this.#closed(restore);
  }

  /** Gives back the column this flow borrowed, once. */
  #handBack() {
    const release = this.#release;
    this.#release = null;
    release?.();
  }

  /** A new space is made at once, named in order, and its editor opens on it
   *  with the name ready to be typed over. */
  async make() {
    if (this.making) return;
    this.open = true;
    this.makeFailed = false;
    const making = this.spaces.map((space) => space.id);
    this.making = making;
    const result = await tabs.createSpace("", FRESH_LOOK);
    // The flow was put away while native was making it: the answer belongs to
    // the request that was abandoned, not to whatever is open now.
    if (this.making !== making) return;
    if (result.outcome === "failed" || result.outcome === "rejected") {
      this.making = null;
      this.makeFailed = true;
    }
  }

  choose(id: string) {
    this.dismiss(true);
    if (id !== this.active?.id) void tabs.switchSpace(id);
  }

  /** Escape steps back from an editor opened from the list, else closes. */
  escape() {
    if (this.editingId !== null && this.fromList) this.#back();
    else this.dismiss(true);
  }

  /** The editor finished (`done`) or was backed out of. */
  finished(done: boolean) {
    if (done || !this.fromList) this.dismiss(true);
    else this.#back();
  }

  /** Steps back to the list, naming the row that opened the editor so it can
   *  take the focus the editor gives up. */
  #back() {
    this.listFocus = this.editingId;
    this.editingId = null;
  }

  /** The list has taken the focus it was asked for. */
  tookFocus() {
    this.listFocus = null;
  }
}
