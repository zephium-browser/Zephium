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
  making = $state.raw<{ profile: string; before: string[]; accepted: boolean } | null>(null);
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
      const request = this.making;
      if (!request) return;
      if (request.profile !== tabs.profile()?.id) {
        untrack(() => this.dismiss());
        return;
      }
      // Create switches to the new space. Another window may have added a row too.
      const made = this.active;
      if (!request.accepted || !made || request.before.includes(made.id)) return;
      untrack(() => {
        this.making = null;
        this.editingId = made.id;
        this.fresh = true;
        this.fromList = false;
      });
    });

    // The operation can settle before the list arrives. Don't leave New Space
    // disabled if that update never comes, or repeat the write on a timeout.
    $effect(() => {
      const request = this.making;
      if (!request?.accepted) return;
      const timer = setTimeout(() => {
        if (this.making !== request) return;
        this.making = null;
        this.makeFailed = true;
      }, 5000);
      return () => clearTimeout(timer);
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
      if (!request) return;
      if (request.profile !== tabs.profile()?.id) {
        untrack(() => requests.take()?.release?.());
        return;
      }
      if (!this.active) return;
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
    if (id !== null) this.making = null;
    this.editingId = id;
    this.fresh = false;
    this.fromList = false;
    this.listFocus = null;
    this.open = true;
  }

  edit(id: string, rename = false) {
    this.making = null;
    this.makeFailed = false;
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
    const profile = tabs.profile()?.id;
    if (!profile || this.making) return;
    this.open = true;
    this.makeFailed = false;
    const request = { profile, before: this.spaces.map((space) => space.id), accepted: false };
    this.making = request;
    let outcome;
    try {
      outcome = (await tabs.createSpace("", FRESH_LOOK)).outcome;
    } catch {
      outcome = "failed";
    }
    if (this.making !== request) return;
    if (outcome === "applied" || outcome === "deferred") {
      this.making = { ...request, accepted: true };
    } else {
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
