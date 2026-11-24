import { SvelteMap } from "svelte/reactivity";
import type {
  DeskIntentV1,
  DeskResponseV1,
  DeskSummaryV1,
  HeldDeskV1,
} from "$shared/ipc/desk-contract";
import { cards, listed, refusal, card, type DeskCard, type DeskRefusal } from "./model";

/** How the desks reach native: one typed call, as `commands.deskCall` will be. */
type DeskPort = { call(intent: DeskIntentV1): Promise<DeskResponseV1> };

export type Done = { ok: true } | { ok: false; refusal: DeskRefusal };
type Asked = { ok: true; confirmation: string; unreadable: number } | Extract<Done, { ok: false }>;
type HeldList = { ok: true; desks: HeldDeskV1[] } | Extract<Done, { ok: false }>;

/** A search drawn but not yet saved, or saved but no longer readable. */
export type SearchMark = "unsaved" | "failed";

const LIST_PAGE = 32;
const LIST_PAGES = 8;
const HELD_PAGE = 64;
const FIND_LIMIT = 32;
const QUERY_BYTES = 256;
export const TITLE_BYTES = 512;

const encoder = new TextEncoder();
/** Cut to whole characters within a byte bound, as the store bounds it. */
export function bounded(text: string, bytes: number): string {
  let out = text.replace(/\s+/gu, " ").trim();
  while (encoder.encode(out).length > bytes) out = [...out].slice(0, -1).join("");
  return out;
}

const refused = (error: unknown, confirmed = true): Extract<Done, { ok: false }> => ({
  ok: false,
  refusal: typeof error === "string" ? refusal(error as never, confirmed) : "busy",
});

class Desks {
  private port = $state.raw<DeskPort | null>(null);
  private list = $state.raw<DeskSummaryV1[]>([]);
  private scope: string | null = null;
  private generation = 0;
  /** The desk in front, as native last said. */
  selected = $state<string | null>(null);
  /** Desks the store set apart and will not decide about by itself. */
  held = $state(0);
  /** Native has answered for this Space. */
  ready = $state(false);
  /** Why the list could not be read, until it can. */
  failure = $state<DeskRefusal | null>(null);
  /** The desk each open tab is a page of; a tab on no desk is absent. */
  readonly pages = new SvelteMap<string, string>();
  readonly marks = new SvelteMap<string, SearchMark>();
  /** A page opened but was not kept because the desk is full, counted so it is said once. */
  notKept = $state.raw<{ serial: number; desk: string | null } | null>(null);

  available = $derived(this.port !== null);
  all: DeskCard[] = $derived(cards(this.list, this.selected));
  current: DeskCard | null = $derived(this.all.find((one) => one.front) ?? null);

  connect(port: DeskPort | null) {
    this.port = port;
    this.clear();
    if (port) void this.refresh();
  }

  /** The profile and Space in front; desks are listed for it alone. */
  follow(scope: string | null) {
    if (scope === this.scope) return;
    this.scope = scope;
    this.clear();
    if (this.port) void this.refresh();
  }

  private clear() {
    this.generation++;
    this.list = [];
    this.selected = null;
    this.held = 0;
    this.ready = false;
    this.failure = null;
    this.notKept = null;
  }

  private async call(
    intent: DeskIntentV1,
  ): Promise<DeskResponseV1 | { kind: "error"; error: unknown }> {
    const port = this.port;
    if (!port) return { kind: "error", error: "unavailable" };
    try {
      return await port.call(intent);
    } catch {
      return { kind: "error", error: "unavailable" };
    }
  }

  async refresh(): Promise<void> {
    const generation = ++this.generation;
    const desks: DeskSummaryV1[] = [];
    let after: string | null = null;
    for (let page = 0; page < LIST_PAGES; page++) {
      const reply = await this.call({ kind: "list", after, limit: LIST_PAGE });
      if (generation !== this.generation) return;
      if (reply.kind !== "listed") {
        this.failure = reply.kind === "error" ? refused(reply.error).refusal : "busy";
        this.ready = true;
        return;
      }
      desks.push(...reply.desks);
      this.selected = reply.selected;
      this.held = reply.held;
      after = reply.next;
      if (after === null) break;
    }
    this.list = desks;
    this.failure = null;
    this.ready = true;
  }

  /** The store's ranked matches for words, and how many desks it set apart. */
  async find(query: string): Promise<DeskCard[] | null> {
    const words = bounded(query, QUERY_BYTES);
    if (!words) return [];
    const reply = await this.call({ kind: "find", query: words, limit: FIND_LIMIT });
    if (reply.kind !== "found") return null;
    this.held = reply.held;
    return reply.desks.map((one) => card(one, this.selected));
  }

  async create(title = ""): Promise<Done> {
    const reply = await this.call({ kind: "create", title: bounded(title, TITLE_BYTES) });
    if (reply.kind === "error") return refused(reply.error);
    if (reply.kind !== "selected") return refused(null);
    this.selected = reply.id;
    await this.refresh();
    return { ok: true };
  }

  async open(id: string): Promise<Done> {
    if (id === this.selected) return { ok: true };
    const reply = await this.call({ kind: "open", id });
    if (reply.kind === "error") return refused(reply.error);
    if (reply.kind !== "selected") return refused(null);
    this.selected = reply.id;
    this.notKept = null;
    await this.refresh();
    return { ok: true };
  }

  /** An empty title gives the desk back the name of its first request. */
  async rename(id: string, title: string): Promise<Done> {
    const desk = this.all.find((one) => one.id === id);
    if (!desk) return { ok: false, refusal: "gone" };
    const reply = await this.call({
      kind: "rename",
      id,
      revision: desk.revision,
      title: bounded(title, TITLE_BYTES),
    });
    if (reply.kind === "error") {
      await this.refresh();
      return refused(reply.error);
    }
    if (reply.kind !== "renamed") return refused(null);
    await this.refresh();
    return { ok: true };
  }

  /** Asked each time the person asks to delete; the answer is never reused. */
  async ask(id: string): Promise<Asked> {
    const reply = await this.call({ kind: "confirm_delete", id });
    if (reply.kind === "error") return refused(reply.error, false);
    if (reply.kind !== "confirmation" || reply.id !== id) return refused(null);
    return { ok: true, confirmation: reply.confirmation, unreadable: reply.unreadable };
  }

  async remove(id: string, confirmation: string): Promise<Done> {
    const reply = await this.call({ kind: "delete", id, confirmation });
    if (reply.kind === "error") {
      await this.refresh();
      return refused(reply.error);
    }
    if (reply.kind !== "erased") return refused(null);
    this.held = reply.held;
    await this.refresh();
    return { ok: true };
  }

  async heldList(): Promise<HeldList> {
    const desks: HeldDeskV1[] = [];
    let after: string | null = null;
    for (let page = 0; page < LIST_PAGES; page++) {
      const reply = await this.call({ kind: "held_list", after, limit: HELD_PAGE });
      if (reply.kind === "error") return refused(reply.error);
      if (reply.kind !== "held") return refused(null);
      desks.push(...reply.desks);
      after = reply.next;
      if (after === null) break;
    }
    return { ok: true, desks };
  }

  async heldRemove(held: HeldDeskV1): Promise<Done> {
    const reply = await this.call({
      kind: "held_delete",
      key: held.key,
      confirmation: held.confirmation,
    });
    await this.refresh();
    if (reply.kind === "error") return refused(reply.error);
    return reply.kind === "erased" ? { ok: true } : refused(null);
  }

  async heldMove(held: HeldDeskV1, space: string): Promise<Done> {
    const reply = await this.call({
      kind: "held_move",
      key: held.key,
      confirmation: held.confirmation,
      space,
    });
    await this.refresh();
    if (reply.kind === "error") return refused(reply.error);
    return reply.kind === "applied" ? { ok: true } : refused(null);
  }

  /** Opens a page kept on the desk in front again, under its own place on the desk. */
  async openPage(page: string): Promise<Done> {
    const desk = this.selected;
    if (!desk) return { ok: false, refusal: "gone" };
    const reply = await this.call({ kind: "open_page", desk, page });
    if (reply.kind === "error") return refused(reply.error);
    return reply.kind === "applied" ? { ok: true } : refused(null);
  }

  /** A page opened as an ordinary tab because the desk in front is full; said once a desk. */
  pageNotKept() {
    if (this.notKept && this.notKept.desk === this.selected) return;
    this.notKept = { serial: (this.notKept?.serial ?? 0) + 1, desk: this.selected };
  }

  shows(tab: string, active: string | null) {
    return listed(tab, this.pages, this.selected, active);
  }

  mark(search: string): SearchMark | null {
    return this.marks.get(search) ?? null;
  }
}

export const desks = new Desks();
