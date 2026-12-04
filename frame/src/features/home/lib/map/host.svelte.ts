import { SvelteMap, SvelteSet } from "svelte/reactivity";
import type { Destination, Entry, HomeMaps, MapSearch } from "$domain/home";
import { automationWatch } from "$session/automation-watch.svelte";
import * as m from "$shared/i18n/messages";
import type { HomeIntent } from "../intent";
import { due, IDLE, shownNode, step, type CardEvent, type CardState } from "./card";
import { folds, touch, touchedAt } from "./fold";
import { mapLayout } from "./layout";
import type { SubItem } from "./subs";
import { pathOf } from "./path";
import { EXTENDS_TO, WIDE } from "./size";
import { Births } from "./branches";
import { mapKeys } from "./keys";

export type MapHostPorts = {
  entries: () => readonly Entry[];
  intent: (intent: HomeIntent) => void;
  /** The person can ask the agent about what they chose. */
  canAsk: () => boolean;
  domain: HomeMaps;
};

const keyOf = (search: string, id: string) => `${search}/${id}`;

/**
 * What a desk's maps share with the layer over them: the hover card and its
 * timing, the quick look, the selection to ask about, which maps are folded,
 * and where each map was born. One per desk frame.
 */
export class MapHost {
  card = $state.raw<CardState>(IDLE);
  /** The quick look open, by destination. */
  look = $state.raw<{ search: string; id: string } | null>(null);
  readonly selected = new SvelteSet<string>();
  readonly expanded = new SvelteSet<string>();
  readonly folded = new SvelteSet<string>();
  readonly folding = new SvelteSet<string>();
  readonly unfolding = new SvelteSet<string>();
  /** Searches whose results the person brought back in front of the path they took. */
  readonly showing = new SvelteSet<string>();
  /** The map the pointer is on. */
  pointer = $state<string | null>(null);
  /** The destination a page came back from, to mark as it is shown. */
  marked = $state.raw<{ search: string; entry: string } | null>(null);
  private readonly births = new Births();
  private timer: ReturnType<typeof setTimeout> | undefined;
  private focuser: ((stop: string) => void) | null = null;
  private readonly opened = Date.now();
  private readonly settling = new SvelteMap<string, ReturnType<typeof setTimeout>>();

  /** What only maps need of Home: readings and the ways a destination opens. */
  readonly domain: HomeMaps;
  /** The room a window gives a map at rest: wide enough for more of it, and how tall it may stand. */
  private room = $state(roomOf());
  private readonly resized = () => {
    const room = roomOf();
    if (room.wide !== this.room.wide || room.tall !== this.room.tall) this.room = room;
  };

  constructor(private readonly ports: MapHostPorts) {
    this.domain = ports.domain;
    if (typeof window !== "undefined") window.addEventListener("resize", this.resized);
  }

  /** A map laid out from where its trunk was born, with its keyboard moves. */
  lay = (search: MapSearch) => {
    const path = pathOf(search).length && !this.showing.has(search.id) ? "path" : "results";
    const laid = mapLayout(search, this.births.of(search), this.expanded, this.room, path);
    return { laid, keys: mapKeys(laid) };
  };

  canAsk = () => this.ports.canAsk();

  find(search: string, id: string): { map: MapSearch; destination: Destination } | null {
    const map = this.ports.entries().find((one) => one.id === search);
    if (map?.kind !== "map") return null;
    const destination = map.destinations.find((one) => one.id === id);
    return destination ? { map, destination } : null;
  }

  /** The canvas that draws the maps hands over how its keyboard moves to a stop. */
  focusWith(focus: ((stop: string) => void) | null) {
    this.focuser = focus;
  }

  go(stop: string) {
    this.focuser?.(stop);
  }

  touch(search: string) {
    touch(search);
  }

  private send(event: CardEvent) {
    this.card = step(this.card, event, performance.now());
    clearTimeout(this.timer);
    const wake = due(this.card);
    if (wake !== null)
      this.timer = setTimeout(
        () => this.send({ kind: "tick" }),
        Math.max(0, wake - performance.now()),
      );
  }

  enter(search: string, id: string) {
    this.send({ kind: "enter", node: keyOf(search, id) });
  }

  /** Shows a destination's card at once: asked for, not rested on. */
  show(search: string, id: string) {
    this.send({ kind: "show", node: keyOf(search, id) });
  }

  leave(search: string, id: string, at?: { x: number; y: number }) {
    this.send({ kind: "leave", node: keyOf(search, id), ...(at ? { at } : {}) });
  }

  onCard(inside: boolean) {
    this.send({ kind: "card", inside });
  }

  move(at: { x: number; y: number }, card: DOMRect | null) {
    if (this.card.mode === "leaving") this.send({ kind: "move", at, card });
  }

  hide() {
    if (this.card.mode !== "idle") this.send({ kind: "hide" });
  }

  /** The card on show, by its destination. */
  shown(): { search: string; id: string } | null {
    const node = shownNode(this.card);
    if (!node) return null;
    const [search, id] = split(node);
    return { search, id };
  }

  /** The destination the pointer or the keyboard rests on, its card shown or about to be. */
  aimed(): { search: string; id: string } | null {
    if (this.card.mode === "idle") return null;
    const [search, id] = split(this.card.node);
    return { search, id };
  }

  toggleLook(search: string, id: string) {
    const open = this.look;
    if (open?.search === search && open.id === id) return this.closeLook();
    this.hide();
    this.touch(search);
    this.look = { search, id };
    void this.domain.read(search, id);
  }

  closeLook() {
    const open = this.look;
    if (!open) return;
    this.look = null;
    this.domain.letGoReading(open.search, open.id);
  }

  /** Brings a search's results back in front of its path, or folds them away again. */
  showResults(search: string, shown = !this.showing.has(search)) {
    this.touch(search);
    if (shown) this.showing.add(search);
    else this.showing.delete(search);
  }

  /** A page opened in front folds the results behind the path; one opened behind leaves them. */
  opening(search: string, background = false) {
    this.touch(search);
    if (background) this.showing.add(search);
    else this.showing.delete(search);
  }

  open(search: string, id: string, background = false) {
    this.touch(search);
    this.ports.intent({ kind: "destination", search, id, background });
  }

  openSub(search: string, sub: SubItem, background = false) {
    this.touch(search);
    if (sub.target.kind === "row") this.ports.intent({ kind: "row", search, row: sub.target.row });
    else
      this.ports.intent({
        kind: "sub",
        search,
        id: sub.target.id,
        sub: sub.target.sub,
        background,
      });
  }

  keep(search: string, id: string) {
    this.touch(search);
    this.ports.intent({ kind: "keep", search, id });
  }

  /** "Watch this": the destination's site, handed to Automations to review as a page watch. */
  watch(search: string, id: string) {
    const destination = this.find(search, id)?.destination;
    if (!destination || !/^[a-z0-9.-]+\.[a-z]{2,}$/iu.test(destination.host)) return;
    this.touch(search);
    automationWatch.ask(
      `https://${destination.host}/`,
      destination.title,
      m.automation_watch_instruction({ site: destination.site || destination.host }),
    );
  }

  /** Asks about what is chosen on this map, or the one in hand when nothing is. */
  ask(search: string, id?: string) {
    if (!this.canAsk()) return;
    const prefix = `d:${search}/`;
    const chosen = [...this.selected].filter((stop) => stop.startsWith(prefix));
    const ids = chosen.length ? chosen.map((stop) => stop.slice(prefix.length)) : id ? [id] : [];
    this.ports.intent({ kind: "ask", search, ids });
  }

  /** Adds a destination to what is chosen for Ask; another map's choice is let go. */
  select(stop: string, search: string) {
    for (const one of [...this.selected])
      if (!one.startsWith(`d:${search}/`)) this.selected.delete(one);
    this.selected.add(stop);
  }

  /** Esc, one step at a time: the card, then the quick look, then the choice. False when nothing was open. */
  back(): boolean {
    if (this.look) {
      this.closeLook();
      return true;
    }
    if (this.card.mode !== "idle") {
      this.hide();
      return true;
    }
    if (this.selected.size) {
      this.selected.clear();
      return true;
    }
    return false;
  }

  expand(search: string, id: string, open?: boolean) {
    const key = keyOf(search, id);
    const want = open ?? !this.expanded.has(key);
    if (want === this.expanded.has(key)) return false;
    if (want) this.expanded.add(key);
    else this.expanded.delete(key);
    this.touch(search);
    return true;
  }

  /** Whether the person has this map in hand, so it must not fold under them. */
  held(search: string, front: string | null): boolean {
    if (this.pointer === search || this.look?.search === search) return true;
    if (this.shown()?.search === search) return true;
    if (!front) return false;
    const map = this.ports.entries().find((one) => one.id === search);
    return map?.kind === "map" && map.pages.some((page) => page.tab === front);
  }

  /**
   * Folds every map the fold rule says to, the newest last. `started` gives
   * when each entry was asked; `front` is the page in front, if any; a
   * `kept` map stays open whatever the rule says.
   */
  sweep(
    started: (entry: Entry) => number,
    front: string | null,
    kept: (search: string) => boolean = () => false,
  ) {
    const entries = this.ports.entries();
    let newer: number | null = null;
    for (const entry of entries) {
      const at = started(entry);
      if (
        entry.kind === "map" &&
        !kept(entry.id) &&
        !this.folded.has(entry.id) &&
        !this.folding.has(entry.id)
      ) {
        const held = touchedAt(entry.id);
        const touched = Math.max(held ?? 0, at);
        if (held === undefined) touch(entry.id, touched);
        if (
          folds({
            folded: false,
            touched,
            newer,
            opened: this.opened,
            held: this.held(entry.id, front),
          })
        )
          this.fold(entry.id);
      }
      newer = Math.max(newer ?? -Infinity, at);
    }
  }

  /** A newer search arrived: every open map not in the person's hand, nor `kept` with it, folds. */
  foldUnder(newest: string, front: string | null, kept: (search: string) => boolean = () => false) {
    for (const entry of this.ports.entries())
      if (
        entry.kind === "map" &&
        entry.id !== newest &&
        !kept(entry.id) &&
        !this.held(entry.id, front)
      )
        this.fold(entry.id);
  }

  /** Folds a map: its nodes contract first, then it stands as a chip. */
  fold(search: string) {
    if (this.folded.has(search) || this.folding.has(search)) return;
    if (this.look?.search === search) this.closeLook();
    if (this.shown()?.search === search) this.hide();
    this.unfolding.delete(search);
    this.folding.add(search);
    clearTimeout(this.settling.get(search));
    this.settling.set(
      search,
      setTimeout(() => this.settleFold(search), 900),
    );
  }

  /** The map's contraction has played; it stands as a chip now. */
  settleFold(search: string) {
    clearTimeout(this.settling.get(search));
    this.settling.delete(search);
    if (!this.folding.delete(search)) return;
    this.folded.add(search);
  }

  unfold(search: string) {
    this.touch(search);
    this.folding.delete(search);
    if (!this.folded.delete(search)) return;
    this.unfolding.add(search);
  }

  unfolded(search: string) {
    this.unfolding.delete(search);
  }

  /** Whether a map is drawn open: unfolded, or still contracting, and held whole. */
  isOpen(search: string) {
    if (this.folded.has(search)) return false;
    const entry = this.ports.entries().find((one) => one.id === search);
    return entry?.kind !== "map" || !entry.light;
  }

  forget(search: string) {
    if (this.aimed()?.search === search) this.hide();
    if (this.look?.search === search) this.closeLook();
    if (this.pointer === search) this.pointer = null;
    if (this.marked?.search === search) this.marked = null;
    clearTimeout(this.settling.get(search));
    this.settling.delete(search);
    this.folding.delete(search);
    this.folded.delete(search);
    this.unfolding.delete(search);
    this.showing.delete(search);
    this.births.forget(search);
    for (const id of this.expanded) if (id.startsWith(`${search}/`)) this.expanded.delete(id);
    for (const id of this.selected) if (id.startsWith(`d:${search}/`)) this.selected.delete(id);
  }

  dispose() {
    if (typeof window !== "undefined") window.removeEventListener("resize", this.resized);
    clearTimeout(this.timer);
    for (const timer of this.settling.values()) clearTimeout(timer);
    this.settling.clear();
    this.card = IDLE;
    this.look = null;
  }
}

function split(key: string): [string, string] {
  const at = key.indexOf("/");
  return [key.slice(0, at), key.slice(at + 1)];
}

/** The desk's frame keeps its field above and its island below: a map stands between. */
const FRAMED = 144;

function roomOf() {
  if (typeof window === "undefined") return { wide: false };
  return {
    wide: window.innerWidth >= WIDE,
    tall: Math.round(Math.max(0, window.innerHeight - FRAMED) / EXTENDS_TO / 40) * 40,
  };
}
