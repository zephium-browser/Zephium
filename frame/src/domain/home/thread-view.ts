import type {
  ContactKind,
  IconRef,
  MomentContact,
  MomentView as NativeMoment,
  SearchEngine,
  ThreadView as NativeThread,
} from "$shared/ipc/bindings";
import { fitPicture, type Entry, type HomeModel, type Picture, type Search } from "./model";

/*
 * Threads, moments and their pages, as native keeps them, drawn with what Home
 * already shows of each search. Native owns joining, frames and the ledger; a
 * search native has not threaded yet stands alone until it does.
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
type MomentSource = { moment: string; node: string };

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
  /** Where its first results are, best first: what its stack shows without a picture. */
  hits: readonly { host: string; icon: IconRef | null }[];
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

export type LedgerEntry = { host: string; kind: ContactKind };

const MAX_PAGES = 24;
const MAX_HITS = 3;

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

function hitsOf(search: Search): MomentView["hits"] {
  const all =
    search.kind === "map"
      ? [...search.destinations].sort((a, b) => a.rank - b.rank)
      : [
          ...(search.kind === "place"
            ? [search.place]
            : search.kind === "compare"
              ? search.places
              : []),
          ...search.also,
        ];
  const seen = new Set<string>();
  const hits: { host: string; icon: IconRef | null }[] = [];
  for (const one of all) {
    if (!one.host || seen.has(one.host)) continue;
    seen.add(one.host);
    hits.push({ host: one.host, icon: one.icon ?? null });
    if (hits.length === MAX_HITS) break;
  }
  return hits;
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

const finite = (value: number | null | undefined): value is number =>
  typeof value === "number" && Number.isFinite(value);

function pagesOf(search: Search, held: NativeMoment | null): OpenedPageView[] {
  const kept = new Map(held?.pages.map((page) => [page.id as string, page]) ?? []);
  const visited = new Map(
    search.kind === "map"
      ? search.destinations.flatMap((one) => (one.opened ? [[one.id, one] as const] : []))
      : [],
  );
  const pages: OpenedPageView[] = search.pages.map((page) => {
    const from = page.from?.kind === "destination" ? visited.get(page.from.id) : undefined;
    const frame = fitPicture(kept.get(page.id)?.frame_ref);
    kept.delete(page.id);
    return {
      id: page.id,
      moment: search.id,
      title: page.title,
      host: page.host,
      icon: page.icon,
      frame: frame ?? page.picture ?? from?.picture ?? null,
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
  // Kept pages Home no longer lists still have their frames.
  for (const page of kept.values())
    pages.push({
      id: page.id,
      moment: search.id,
      title: page.title,
      host: page.host,
      icon: null,
      frame: fitPicture(page.frame_ref),
      live: false,
    });
  return pages.slice(0, MAX_PAGES);
}

function momentOf(
  search: Search,
  thread: string,
  at: number,
  held: NativeMoment | null,
  from: MomentSource | null,
): MomentView {
  return {
    id: search.id,
    thread,
    kind: "search",
    query: search.text,
    engine: search.engine,
    at,
    from,
    state: stateOf(search),
    finding: findingOf(search),
    pages: pagesOf(search, held),
    results: search.results.picture,
    hits: hitsOf(search),
    contacted: held && finite(held.contacted_hosts) ? held.contacted_hosts : 0,
  };
}

/**
 * The desk's threads: native's, for the searches Home draws, in the order they
 * were asked. `nodes` names the node a follow-up was drawn from, for display;
 * which moment it follows is native's.
 */
export function deskThreads(
  model: HomeModel,
  threads: readonly NativeThread[] | null,
  nodes: ReadonlyMap<string, string> = new Map(),
): DeskThreads {
  const asked = new Map<string, [Search, number]>();
  for (const day of [model.today, ...model.earlier])
    for (const entry of day.entries as readonly Entry[])
      if (entry.kind !== "address") asked.set(entry.id, [entry, startOf(day.key, entry.at)]);
  const drawn: { id: string; moments: MomentView[] }[] = [];
  const placed = new Set<string>();
  for (const thread of threads ?? []) {
    const held = thread.moments
      .filter((one) => asked.has(one.id) && !placed.has(one.id))
      .map((one) => ({ one, at: asked.get(one.id)![1], exact: finite(one.at) ? one.at : 0 }))
      .sort((a, b) => a.at - b.at || a.exact - b.exact);
    if (!held.length) continue;
    const ids = new Set(held.map(({ one }) => one.id));
    const moments = held.map(({ one, at }) => {
      placed.add(one.id);
      const source = one.source_moment;
      const from =
        source && source !== one.id && ids.has(source)
          ? { moment: source, node: nodes.get(one.id) ?? `m:${source}` }
          : null;
      return momentOf(asked.get(one.id)![0], thread.id, at, one, from);
    });
    drawn.push({ id: thread.id, moments });
  }
  for (const [id, [search, at]] of asked)
    if (!placed.has(id))
      drawn.push({ id: `t:${id}`, moments: [momentOf(search, `t:${id}`, at, null, null)] });
  drawn.sort((a, b) => a.moments[0]!.at - b.moments[0]!.at);
  return {
    threads: drawn.map(({ id, moments }) => ({
      id,
      title: moments[0]!.query,
      created: moments[0]!.at,
      updated: moments.at(-1)!.at,
      moments,
    })),
  };
}

/** Pages of native's threads, newest moments first, as one list: a thread can span pages. */
export function mergePages(pages: readonly (readonly NativeThread[])[]): NativeThread[] {
  const merged = new Map<string, NativeThread & { moments: NativeMoment[] }>();
  for (const page of pages)
    for (const thread of page) {
      const held = merged.get(thread.id);
      if (held) held.moments.push(...thread.moments);
      else merged.set(thread.id, { ...thread, moments: [...thread.moments] });
    }
  return [...merged.values()];
}

const LEDGER_KINDS = new Set<ContactKind>([
  "engine",
  "cookieless_read",
  "engine_icon",
  "fallback_icon",
]);
const MAX_LEDGER = 256;

/** The hosts a moment contacted as native recorded them, malformed rows left out. */
export function ledgerRows(contacts: readonly MomentContact[]): LedgerEntry[] {
  return contacts
    .slice(0, MAX_LEDGER)
    .filter((one) => typeof one.host === "string" && one.host && LEDGER_KINDS.has(one.kind));
}
