import type { HeldDeskV1 } from "$shared/ipc/bindings";
import { desks, matching, merged, type DeskCard, type DeskRefusal, type Done } from "$domain/desks";

export type Asking =
  | { kind: "desk"; id: string; confirmation: string; unreadable: number; current: () => boolean }
  | { kind: "held"; held: HeldDeskV1; current: () => boolean };

/** What went wrong, where, and what the person can do next; null for nothing but a dismissal. */
export type Trouble = { at: string | null; refusal: DeskRefusal; again: (() => void) | null };

const FIND_WAIT = 140;

/**
 * The Space's desks folded out of the Desk row: what is shown, what is being
 * renamed or asked about, and what was refused. Every change goes through
 * native; nothing here claims a desk changed before native says it did.
 */
export class Shelf {
  query = $state("");
  finding = $state(false);
  /** The store's ranked matches for the words in the field. */
  found = $state.raw<DeskCard[] | null>(null);
  view = $state<"desks" | "held">("desks");
  renaming = $state<string | null>(null);
  asking = $state.raw<Asking | null>(null);
  trouble = $state.raw<Trouble | null>(null);
  /** The desk or set-apart key native is working on for the person. */
  working = $state<string | null>(null);
  held = $state.raw<HeldDeskV1[] | null>(null);
  private serial = 0;
  private live = true;
  private timer: ReturnType<typeof setTimeout> | null = null;

  shown: DeskCard[] = $derived(
    this.query.trim() ? merged(matching(desks.all, this.query), this.found ?? []) : desks.all,
  );

  constructor(private done: () => void) {}

  dispose() {
    this.live = false;
    this.serial++;
    if (this.timer) clearTimeout(this.timer);
  }

  search(query: string) {
    this.query = query;
    this.found = null;
    if (this.trouble?.at === "find") this.trouble = null;
    const serial = ++this.serial;
    if (this.timer) clearTimeout(this.timer);
    this.finding = !!query.trim();
    if (!this.finding) return;
    this.timer = setTimeout(() => {
      void desks.find(query).then((reply) => {
        if (serial !== this.serial) return;
        this.finding = false;
        if (reply.ok) this.found = reply.desks;
        else if ("refusal" in reply)
          this.trouble = { at: "find", refusal: reply.refusal, again: () => this.search(query) };
      });
    }, FIND_WAIT);
  }

  private settle(at: string | null, done: Done, again: (() => void) | null): boolean {
    if (!this.live) return false;
    this.working = null;
    if (done.ok) return true;
    if ("refusal" in done)
      this.trouble = {
        at,
        refusal: done.refusal,
        again: done.refusal === "unknown" ? null : again,
      };
    return false;
  }

  private begin(at: string) {
    if (this.working !== null) return false;
    this.asking = null;
    this.working = at;
    this.trouble = null;
    return true;
  }

  async open(id: string) {
    if (!this.begin(id)) return;
    if (this.settle(id, await desks.open(id), () => void this.open(id))) this.done();
  }

  /** Words in the field that name no desk yet: a new desk can take them as its name. */
  naming = $derived.by(() => {
    const words = this.query.replace(/\s+/gu, " ").trim();
    if (!words) return null;
    const same = words.toLocaleLowerCase();
    return desks.all.some((one) => one.name?.toLocaleLowerCase() === same) ? null : words;
  });

  async create(title = this.naming ?? "") {
    if (!this.begin("new")) return;
    const done = await desks.create(title);
    const again =
      done.ok || !("refusal" in done) || done.refusal !== "busy"
        ? null
        : () => void this.create(title);
    if (this.settle("new", done, again)) this.done();
  }

  rename(id: string) {
    this.asking = null;
    this.trouble = null;
    this.renaming = id;
  }

  async commit(id: string, title: string) {
    if (this.renaming !== id) return;
    this.renaming = null;
    const desk = this.shown.find((one) => one.id === id);
    if (!desk || title.trim() === (desk.titled ? (desk.name ?? "") : "")) return;
    if (!this.begin(id)) return;
    this.settle(id, await desks.rename(id, title), () => this.rename(id));
    if (this.live && this.query) this.search(this.query);
  }

  /** Asks native what deleting would take, fresh each time the person asks. */
  async ask(id: string) {
    this.renaming = null;
    this.asking = null;
    if (!this.begin(id)) return;
    const current = desks.watch();
    const asked = await desks.ask(id);
    if (!this.live) return;
    this.working = null;
    if (asked.ok)
      this.asking = {
        kind: "desk",
        id,
        confirmation: asked.confirmation,
        unreadable: asked.unreadable,
        current,
      };
    else if ("refusal" in asked)
      this.trouble = { at: id, refusal: asked.refusal, again: this.retry(asked.refusal, id) };
  }

  keep() {
    this.asking = null;
  }

  async confirm() {
    const asking = this.asking;
    if (!asking) return;
    this.asking = null;
    if (!asking.current()) {
      this.trouble = {
        at: asking.kind === "held" ? asking.held.key : asking.id,
        refusal: "changed",
        again: null,
      };
      return;
    }
    if (asking.kind === "held") return this.removeHeld(asking.held);
    if (!this.begin(asking.id)) return;
    const done = await desks.remove(asking.id, asking.confirmation);
    this.settle(
      asking.id,
      done,
      done.ok || !("refusal" in done) ? null : this.retry(done.refusal, asking.id),
    );
    if (this.live && this.query) this.search(this.query);
  }

  /** A refused delete is asked about again only on the person's own press. */
  private retry(refusal: DeskRefusal, id: string) {
    return refusal === "gone" || refusal === "invalid" || refusal === "unknown"
      ? null
      : () => void this.ask(id);
  }

  dismiss() {
    this.trouble = null;
  }

  async showHeld() {
    if (this.working !== null) return;
    this.view = "held";
    this.asking = null;
    this.trouble = null;
    await this.readHeld();
  }

  private async readHeld() {
    const list = await desks.heldList();
    if (!this.live || this.view !== "held") return;
    if (list.ok) this.held = list.desks;
    else if ("refusal" in list && !this.trouble)
      this.trouble = { at: "held", refusal: list.refusal, again: () => void this.readHeld() };
  }

  back() {
    this.view = "desks";
    this.asking = null;
    this.trouble = null;
  }

  askHeld(held: HeldDeskV1) {
    if (this.working !== null) return;
    this.trouble = null;
    this.asking = { kind: "held", held, current: desks.watch() };
  }

  async move(held: HeldDeskV1, space: string) {
    if (!this.begin(held.key)) return;
    const done = await desks.heldMove(held, space);
    if (this.settle(held.key, done, null)) {
      await this.readHeld();
      if (desks.held === 0) this.back();
    }
  }

  private async removeHeld(held: HeldDeskV1) {
    if (!this.begin(held.key)) return;
    if (this.settle(held.key, await desks.heldRemove(held), null)) {
      await this.readHeld();
      if (desks.held === 0) this.back();
    }
  }
}
