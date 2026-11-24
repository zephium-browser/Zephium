import type { HeldDeskV1 } from "$shared/ipc/desk-contract";
import { desks, matching, merged, type DeskCard, type DeskRefusal, type Done } from "$domain/desks";

export type Asking =
  | { kind: "desk"; id: string; confirmation: string; unreadable: number }
  | { kind: "held"; held: HeldDeskV1 };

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
  private timer: ReturnType<typeof setTimeout> | null = null;

  shown: DeskCard[] = $derived(
    this.query.trim() ? merged(matching(desks.all, this.query), this.found ?? []) : desks.all,
  );

  /** `opened` is true when a desk came to the front. */
  constructor(private done: (opened: boolean) => void) {}

  dispose() {
    this.serial++;
    if (this.timer) clearTimeout(this.timer);
  }

  search(query: string) {
    this.query = query;
    this.found = null;
    const serial = ++this.serial;
    if (this.timer) clearTimeout(this.timer);
    if (!query.trim()) return;
    this.timer = setTimeout(() => {
      void desks.find(query).then((found) => {
        if (serial === this.serial) this.found = found;
      });
    }, FIND_WAIT);
  }

  private settle(at: string | null, done: Done, again: (() => void) | null): boolean {
    this.working = null;
    if (done.ok) return true;
    this.trouble = { at, refusal: done.refusal, again };
    return false;
  }

  private begin(at: string) {
    if (this.working !== null) return false;
    this.working = at;
    this.trouble = null;
    return true;
  }

  async open(id: string) {
    if (!this.begin(id)) return;
    if (this.settle(id, await desks.open(id), () => void this.open(id))) this.done(true);
  }

  /** Words in the field that name no desk yet: a new desk can take them as its name. */
  naming = $derived.by(() => {
    const words = this.query.replace(/\s+/gu, " ").trim();
    if (!words) return null;
    const same = words.toLocaleLowerCase();
    return desks.all.some((one) => one.name?.toLocaleLowerCase() === same) ? null : words;
  });

  async create() {
    if (!this.begin("new")) return;
    const done = await desks.create(this.naming ?? "");
    const again = done.ok || done.refusal !== "busy" ? null : () => void this.create();
    if (this.settle("new", done, again)) this.done(true);
  }

  rename(id: string) {
    this.asking = null;
    this.trouble = null;
    this.renaming = id;
  }

  async commit(id: string, title: string) {
    if (this.renaming !== id) return;
    this.renaming = null;
    const desk = desks.all.find((one) => one.id === id);
    if (!desk || title.trim() === (desk.titled ? (desk.name ?? "") : "")) return;
    if (!this.begin(id)) return;
    this.settle(id, await desks.rename(id, title), () => this.rename(id));
  }

  /** Asks native what deleting would take, fresh each time the person asks. */
  async ask(id: string) {
    this.renaming = null;
    this.asking = null;
    if (!this.begin(id)) return;
    const asked = await desks.ask(id);
    this.working = null;
    if (asked.ok)
      this.asking = {
        kind: "desk",
        id,
        confirmation: asked.confirmation,
        unreadable: asked.unreadable,
      };
    else this.trouble = { at: id, refusal: asked.refusal, again: this.retry(asked.refusal, id) };
  }

  keep() {
    this.asking = null;
  }

  async confirm() {
    const asking = this.asking;
    if (!asking) return;
    this.asking = null;
    if (asking.kind === "held") return this.removeHeld(asking.held);
    if (!this.begin(asking.id)) return;
    const done = await desks.remove(asking.id, asking.confirmation);
    this.settle(asking.id, done, done.ok ? null : this.retry(done.refusal, asking.id));
  }

  /** A refused delete is asked about again only on the person's own press. */
  private retry(refusal: DeskRefusal, id: string) {
    return refusal === "gone" || refusal === "invalid" ? null : () => void this.ask(id);
  }

  dismiss() {
    this.trouble = null;
  }

  async showHeld() {
    this.view = "held";
    this.asking = null;
    this.trouble = null;
    await this.readHeld();
  }

  private async readHeld() {
    const list = await desks.heldList();
    if (list.ok) this.held = list.desks;
    else this.trouble = { at: "held", refusal: list.refusal, again: () => void this.readHeld() };
  }

  back() {
    this.view = "desks";
    this.asking = null;
    this.trouble = null;
  }

  askHeld(held: HeldDeskV1) {
    this.trouble = null;
    this.asking = { kind: "held", held };
  }

  async move(held: HeldDeskV1, space: string) {
    if (!this.begin(held.key)) return;
    const done = await desks.heldMove(held, space);
    this.settle(held.key, done, null);
    await this.readHeld();
    if (desks.held === 0) this.back();
  }

  private async removeHeld(held: HeldDeskV1) {
    if (!this.begin(held.key)) return;
    this.settle(held.key, await desks.heldRemove(held), null);
    await this.readHeld();
    if (desks.held === 0) this.back();
  }
}
