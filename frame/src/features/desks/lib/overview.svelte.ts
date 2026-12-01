import { SvelteMap } from "svelte/reactivity";
import * as m from "$shared/i18n/messages";
import { deskAgents } from "$domain/desk-agents";
import {
  deskChangeRefusal,
  deskLabel,
  desks,
  matching,
  type DeskCard,
  type Done,
} from "$domain/desks";
import { tabs } from "$domain/tabs";
import { archiveDesk, deskToast } from "$session/desk-toast.svelte";
import { keptMiniature, miniature, type Miniature } from "./miniature";

export type DeskState = "running" | "waiting" | null;

/** What an agent is doing on a desk: the one in front from its requests, the rest as native reports them. */
export function deskState(desk: Pick<DeskCard, "id" | "front">): DeskState {
  const live = deskAgents.current;
  if (!live) return null;
  if (desk.front) {
    if (live.requests.some((one) => one.state === "waiting")) return "waiting";
    return live.requests.some((one) => one.state === "starting" || one.state === "working")
      ? "running"
      : null;
  }
  const away = live.elsewhere.find((one) => one.desk === desk.id);
  return away?.waiting ? "waiting" : away?.working ? "running" : null;
}

const PREVIEW_THREADS = 12;
const PREVIEW_DESKS = 48;

/**
 * The desks overview: what is shown for the words typed, which desk the keys
 * are on, and each desk's picture read from its own threads. Every change goes
 * through native; nothing here says a desk changed before native does.
 */
export class Overview {
  query = $state("");
  active = $state<string | null>(null);
  renaming = $state<string | null>(null);
  trouble = $state.raw<{ at: string; text: string } | null>(null);
  working = $state<string | null>(null);
  readonly previews = new SvelteMap<string, Miniature>();
  private live = true;

  shown: DeskCard[] = $derived(matching(desks.listed, this.query));
  archived: DeskCard[] = $derived(matching(desks.archived, this.query));
  /** Every desk the keys can reach, in the order drawn. */
  stops: DeskCard[] = $derived([...this.shown, ...this.archived]);
  naming = $derived.by(() => {
    const words = this.query.replace(/\s+/gu, " ").trim();
    if (!words) return null;
    const same = words.toLocaleLowerCase();
    return desks.all.some((one) => one.name?.toLocaleLowerCase() === same) ? null : words;
  });

  constructor(private close: () => void) {}

  dispose() {
    this.live = false;
  }

  /** Reads the pictures of the first desks once; a desk with no threads draws its empty ground. */
  async read() {
    for (const desk of [...desks.listed, ...desks.archived].slice(0, PREVIEW_DESKS)) {
      if (!this.live) return;
      if (this.previews.has(desk.id)) continue;
      const reply = await desks.threads(desk.id, null, PREVIEW_THREADS);
      if (!this.live) return;
      if (reply.ok && reply.value.view.desk === desk.id)
        this.previews.set(desk.id, miniature(reply.value.view.threads));
    }
  }

  /** A desk's picture: its threads, else what it keeps, as the left side lists its pages. */
  picture(desk: DeskCard): Miniature | undefined {
    const drawn = this.previews.get(desk.id);
    if (!drawn || drawn.threads.length > 0) return drawn;
    const kept = tabs.tabs().filter((tab) => !tab.home && tab.desk_id === desk.id);
    return kept.length > 0 || desk.pages > 0 ? keptMiniature(kept, desk.pages) : drawn;
  }

  find(query: string) {
    this.query = query;
    this.active = this.stops[0]?.id ?? null;
  }

  /** Moves the keys by `by` desks; a grid row is `columns` desks wide. */
  step(by: number) {
    const list = this.stops;
    if (list.length === 0) return;
    const at = list.findIndex((one) => one.id === this.active);
    const next = at === -1 ? 0 : Math.max(0, Math.min(list.length - 1, at + by));
    this.active = list[next]!.id;
  }

  private begin(at: string) {
    if (this.working !== null) return false;
    this.working = at;
    this.trouble = null;
    return true;
  }

  private settle(at: string, done: Done, name: string, archiving = false): boolean {
    if (!this.live) return false;
    this.working = null;
    if (done.ok) return true;
    if ("refusal" in done)
      this.trouble = { at, text: deskChangeRefusal(done.refusal, name, archiving) };
    return false;
  }

  async open(desk: DeskCard) {
    if (desk.archived) return this.restore(desk, true);
    if (desk.front) return this.close();
    if (!this.begin(desk.id)) return;
    if (this.settle(desk.id, await desks.open(desk.id), deskLabel(desk))) this.close();
  }

  async create() {
    if (!this.begin("new")) return;
    if (this.settle("new", await desks.create(this.naming ?? ""), m.desks_new())) this.close();
  }

  async rename(desk: DeskCard, title: string) {
    this.renaming = null;
    if (title === (desk.titled ? (desk.name ?? "") : "")) return;
    if (!this.begin(desk.id)) return;
    this.settle(desk.id, await desks.rename(desk.id, title), deskLabel(desk));
  }

  async archive(desk: DeskCard) {
    if (!this.begin(desk.id)) return;
    this.settle(desk.id, await archiveDesk(desk, false), deskLabel(desk), true);
  }

  async restore(desk: DeskCard, open = false) {
    if (!this.begin(desk.id)) return;
    const name = deskLabel(desk);
    const done = open ? await desks.open(desk.id) : await desks.restore(desk.id);
    if (!this.settle(desk.id, done, name)) return;
    if (open) this.close();
    else deskToast.say(m.desks_restored_one({ name }));
  }

  async merge(desk: DeskCard, into: DeskCard) {
    if (!this.begin(desk.id)) return;
    const done = await desks.merge(desk.id, into.id);
    if (this.settle(desk.id, done, deskLabel(desk)))
      deskToast.say(m.desks_merged({ name: deskLabel(into) }));
  }
}
