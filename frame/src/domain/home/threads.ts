import { SvelteMap } from "svelte/reactivity";
import type { IconRef, SearchEngine } from "$shared/ipc/bindings";
import type { Entry, HomeModel, Picture, Search } from "./model";

/*
 * Threads, moments and their pages, as the desk draws them. Native will own
 * them (threads, joining, frames and the ledger); until its IPC lands they are
 * derived here from Home's searches, under the names native will use, so the
 * swap stays inside this file.
 */

type OpenedPageView = {
  id: string;
  moment: string;
  title: string;
  host: string;
  icon: IconRef | null;
  /** The page's last frame, once one was captured. */
  frame: Picture | null;
  live: boolean;
};

/** The node a follow-up was asked from, on the moment it grows from. */
export type MomentSource = { moment: string; node: string };

type MomentView = {
  id: string;
  thread: string;
  kind: "search" | "agent";
  query: string;
  engine: SearchEngine | null;
  /** When it was asked, in ms since the epoch. */
  at: number;
  from: MomentSource | null;
  state: "reading" | "settled" | "failed";
  /** What came of it, in one line: the result's headline or the map's top read. */
  finding: string | null;
  pages: readonly OpenedPageView[];
  /** The engine's results page, as the map's root shows it. */
  results: Picture | null;
  /** How many hosts it contacted, all without cookies. */
  contacted: number;
};

export type ThreadView = {
  id: string;
  title: string;
  created: number;
  updated: number;
  /** Oldest first. */
  moments: readonly MomentView[];
};

/** A desk's threads, oldest first. */
type DeskThreads = { threads: readonly ThreadView[] };

export type LedgerEntry = {
  host: string;
  kind: "engine" | "cookieless" | "engine_icon" | "fallback_icon";
};

type Answer<T> = { ok: true; value: T } | { ok: false; refusal: "unavailable" };
const unavailable = { ok: false, refusal: "unavailable" } as const;

const ENGINE_HOST: Record<SearchEngine, string | null> = {
  google: "google.com",
  bing: "bing.com",
  duckduckgo: "duckduckgo.com",
  brave: "search.brave.com",
  custom: null,
};

const joins = new SvelteMap<string, MomentSource>();
let ledgers = new Map<string, readonly LedgerEntry[]>();

/** A follow-up asked from a node joins that node's thread. */
export function join(moment: string, from: MomentSource) {
  if (moment !== from.moment) joins.set(moment, from);
}

function ledgerOf(search: Search): readonly LedgerEntry[] {
  const engine = search.engine ? ENGINE_HOST[search.engine] : null;
  const entries: LedgerEntry[] = engine ? [{ host: engine, kind: "engine" }] : [];
  const read = new Set<string>();
  let icons = false;
  if (search.kind === "map")
    for (const destination of search.destinations) {
      if (destination.icon) icons = true;
      if (destination.glance === "deferred" || read.has(destination.host)) continue;
      read.add(destination.host);
      entries.push({ host: destination.host, kind: "cookieless" });
    }
  for (const place of search.kind === "place"
    ? [search.place]
    : search.kind === "compare"
      ? search.places
      : [])
    if (place.host && !read.has(place.host)) {
      read.add(place.host);
      entries.push({ host: place.host, kind: "cookieless" });
    }
  if (engine && icons) entries.push({ host: engine, kind: "engine_icon" });
  return entries;
}

function findingOf(search: Search): string | null {
  if (search.kind === "map") {
    const top = search.destinations.find((one) => one.id === search.lead) ?? search.destinations[0];
    if (!top) return null;
    const glance = typeof top.glance === "object" && "title" in top.glance ? top.glance : null;
    return `${top.site || top.host} · ${glance?.title ?? top.title}`;
  }
  const place =
    search.kind === "place" ? search.place : search.kind === "compare" ? search.places[0] : null;
  return place?.title || search.also[0]?.title || null;
}

function stateOf(search: Search): MomentView["state"] {
  if (search.kind === "map")
    return search.state === "failed"
      ? "failed"
      : search.state === "settled"
        ? "settled"
        : "reading";
  if (search.results.state === "reading") return "reading";
  return search.results.state === "failed" ? "failed" : "settled";
}

const startOf = (key: string, minutes: number) => {
  const [year, month, date] = key.split("-").map(Number);
  return new Date(year!, month! - 1, date!, 0, minutes).getTime();
};

function momentOf(search: Search, thread: string, at: number): MomentView {
  const ledger = ledgerOf(search);
  const visited = new Map(
    search.kind === "map"
      ? search.destinations.flatMap((one) => (one.opened ? [[one.id, one] as const] : []))
      : [],
  );
  const pages: OpenedPageView[] = search.pages.map((page) => {
    const from = page.from?.kind === "destination" ? visited.get(page.from.id) : undefined;
    return {
      id: page.id,
      moment: search.id,
      title: page.title,
      host: page.host,
      icon: page.icon,
      frame: page.picture ?? from?.picture ?? null,
      live: !!page.tab,
    };
  });
  for (const destination of visited.values())
    if (
      !search.pages.some(
        (page) => page.from?.kind === "destination" && page.from.id === destination.id,
      )
    )
      pages.push({
        id: `d:${destination.id}`,
        moment: search.id,
        title: destination.title,
        host: destination.host,
        icon: destination.icon,
        frame: destination.picture,
        live: !!destination.opened?.tab,
      });
  return {
    id: search.id,
    thread,
    kind: "search",
    query: search.text,
    engine: search.engine,
    at,
    from: joins.get(search.id) ?? null,
    state: stateOf(search),
    finding: findingOf(search),
    pages,
    results: search.results.picture,
    contacted: new Set(ledger.map((entry) => entry.host)).size,
  };
}

/** The desk's threads from Home's searches: one each, unless a follow-up joined an earlier one. */
export function deskThreads(model: HomeModel): DeskThreads {
  const asked: [Entry, number][] = [model.today, ...model.earlier].flatMap((day) =>
    day.entries.map((entry) => [entry, startOf(day.key, entry.at)] as [Entry, number]),
  );
  asked.sort((a, b) => a[1] - b[1]);
  const threads: { id: string; moments: MomentView[] }[] = [];
  const threadOf = new Map<string, (typeof threads)[number]>();
  const next = new Map<string, readonly LedgerEntry[]>();
  for (const [entry, at] of asked) {
    if (entry.kind === "address") continue;
    next.set(entry.id, ledgerOf(entry));
    const source = joins.get(entry.id);
    const joined = source ? threadOf.get(source.moment) : undefined;
    const thread = joined ?? { id: `t:${entry.id}`, moments: [] };
    if (!joined) threads.push(thread);
    thread.moments.push(momentOf(entry, thread.id, at));
    threadOf.set(entry.id, thread);
  }
  for (const id of joins.keys()) if (!threadOf.has(id)) joins.delete(id);
  ledgers = next;
  return {
    threads: threads.map(({ id, moments }) => ({
      id,
      title: moments[0]!.query,
      created: moments[0]!.at,
      updated: moments.at(-1)!.at,
      moments,
    })),
  };
}

/** What native will answer for these intents; until it does, only the ledger is read here. */
export const threadCommands = {
  threadMoveMoment: async (_moment: string, _thread: string | null): Promise<Answer<null>> =>
    unavailable,
  threadSplit: async (_moment: string): Promise<Answer<null>> => unavailable,
  pagePin: async (_page: string, _pinned: boolean): Promise<Answer<null>> => unavailable,
  pageRestore: async (_page: string): Promise<Answer<null>> => unavailable,
  momentLedger: async (moment: string): Promise<Answer<readonly LedgerEntry[]>> => {
    const ledger = ledgers.get(moment);
    return ledger ? { ok: true, value: ledger } : unavailable;
  },
};
