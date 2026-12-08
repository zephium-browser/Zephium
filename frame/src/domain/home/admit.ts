import type {
  HomeDeskPageV1,
  HomeDeskV1,
  HomePageV1,
  HomeSearchV1_Serialize,
  HomeSnapshotV1_Serialize,
  IconRef,
  MapEntry_Serialize,
  MapFailure,
  MapPlace_Serialize,
  TabView,
} from "$shared/ipc/bindings";
import { replay, type MapState } from "./fold";
import {
  clean,
  fitIcon,
  fitId,
  fitPicture,
  fitPreview,
  MAX_ACTIONS,
  MAX_ALSO,
  MAX_CHILDREN,
  MAX_DESTINATIONS,
  MAX_KNOWN,
  MAX_LABEL,
  MAX_MORE,
  MAX_PAGES,
  MAX_ROWS,
  MAX_SEARCHES,
  MAX_SOCIAL,
  network,
  type Address,
  type MapSearch,
  type Day,
  type Entry,
  type HomeModel,
  type Inside,
  type Opened,
  type Origin,
  type Place,
  type Refusal,
  type ResultsPage,
  type Row,
  type Section,
} from "./model";

/** What the frame itself holds about a search beside native state. */
export type Local = {
  /** Insides the person opened, by `search/entry`. */
  unfolded: ReadonlySet<string>;
  /** Insides asked for and admitted, not yet answered on the stream, by `search/entry`. */
  waiting: ReadonlySet<string>;
  /** Insides refused at admission, by `search/entry`. */
  refused: ReadonlyMap<string, Refusal>;
  tabs: ReadonlyMap<string, TabView>;
};

const label = (text: string) => clean(text, MAX_LABEL);

/** A local date key and the minutes after its midnight. */
function when(atMs: number | null, now: number): { day: string; at: number } {
  const date = new Date(atMs !== null && Number.isFinite(atMs) && atMs > 0 ? atMs : now);
  const pad = (value: number) => String(value).padStart(2, "0");
  return {
    day: `${date.getFullYear()}-${pad(date.getMonth() + 1)}-${pad(date.getDate())}`,
    at: date.getHours() * 60 + date.getMinutes(),
  };
}

function section(entry: MapEntry_Serialize): Section | null {
  const id = fitId(entry.id);
  const text = label(entry.label);
  return id && text ? { id, label: text } : null;
}

const sections = (entries: readonly MapEntry_Serialize[], limit: number) =>
  entries.flatMap((entry) => section(entry) ?? []).slice(0, limit);

function child(entry: MapEntry_Serialize, opened: ReadonlySet<string>): Row | null {
  const head = section(entry);
  if (!head) return null;
  return {
    ...head,
    host: entry.off_site && entry.host ? label(entry.host) || null : null,
    known: [],
    opens: false,
    menu: false,
    inside: null,
    opened: opened.has(head.id),
  };
}

function row(
  entry: MapEntry_Serialize,
  key: string,
  slot: number,
  local: Local,
  opened: ReadonlySet<string>,
  why: ReadonlyMap<string, MapFailure>,
): Row | null {
  const head = child(entry, opened);
  if (!head) return null;
  const menu = entry.menu_only;
  const children = entry.children.flatMap((next) => child(next, opened) ?? []);
  const held = children.slice(0, MAX_CHILDREN);
  const local_ = `${key}/${head.id}`;
  let inside: Inside | null = null;
  if (menu) inside = { state: "open", rows: held, more: children.length > MAX_CHILDREN };
  else if (entry.open && local.unfolded.has(local_)) {
    const refused = local.refused.get(local_) ?? why.get(`${slot}/${head.id}`);
    if (entry.read === "read" && held.length)
      inside = { state: "open", rows: held, more: entry.more || children.length > MAX_CHILDREN };
    else if (entry.read === "refused" || refused)
      inside = { state: "refused", reason: refused ?? "unreadable" };
    else if (entry.read === "queued" || local.waiting.has(local_)) inside = { state: "opening" };
  }
  return {
    ...head,
    host: menu ? null : head.host,
    known: menu ? [] : held.slice(0, MAX_KNOWN).map(({ id, label }) => ({ id, label })),
    opens: !menu && entry.open,
    menu,
    inside,
    opened: !menu && head.opened,
  };
}

/** A menu with nothing held under it leads nowhere, and is not drawn. */
const leads = (row: Row) =>
  !row.menu || (row.inside?.state === "open" && row.inside.rows.length > 0);

function place(
  search: HomeSearchV1_Serialize,
  map: MapState,
  slot: 0 | 1,
  local: Local,
  pages: readonly HomePageV1[],
): Place {
  const opened = new Set(
    pages.flatMap((one) => (one.slot === slot && one.entry ? [one.entry] : [])),
  );
  const state = map.places[slot];
  const official = slot === 0 ? map.first?.official : null;
  const held = search.places?.[slot];
  const base: Place = {
    id: String(slot),
    title: label(official?.title ?? ""),
    host: official ? hostOf(official.site) : "",
    state: "arriving",
    thin: false,
    failure: null,
    rows: [],
    more: [],
    actions: [],
    social: [],
    asked: null,
    icon:
      fitIcon(held?.icon) ??
      icon(
        pages.filter((one) => one.slot === slot),
        local.tabs,
      ),
    picture: fitPicture(held?.picture),
  };
  const ended = map.end !== null;
  if (state?.kind === "failed") return { ...base, state: "failed", failure: state.failure };
  if (!state) {
    // Only the first place is named by the results; a second is known when it arrives.
    if (ended || (slot === 0 && map.first && !official))
      return {
        ...base,
        state: "failed",
        failure: map.end?.kind === "failed" ? map.end.failure : "missing",
      };
    return base;
  }
  const source: MapPlace_Serialize = state.place;
  const key = search.id;
  const of = (tier: MapEntry_Serialize["tier"]) =>
    source.sections.filter((entry) => entry.tier === tier);
  const rows = of("primary")
    .flatMap((entry) => row(entry, key, slot, local, opened, map.refused) ?? [])
    .filter(leads)
    .slice(0, MAX_ROWS);
  const asked = fitId(source.focus);
  return {
    ...base,
    title: label(source.title) || label(source.host),
    host: label(source.host),
    state: state.complete || ended || !map.live ? "settled" : "arriving",
    thin: source.notes.thin === true,
    rows,
    more: sections(of("secondary"), MAX_MORE),
    actions: sections(of("action"), MAX_ACTIONS),
    social: [...new Set(source.social)].filter(network).slice(0, MAX_SOCIAL),
    asked: rows.some((one) => one.id === asked) ? asked : null,
  };
}

/** A site's host from its address, as text to show and nothing more. */
function hostOf(site: string): string {
  try {
    return label(new URL(site).hostname);
  } catch {
    return "";
  }
}

/** The ids of a map's destinations, which name the rows of pages opened from them. */
const namedOf = (map: MapState | null): ReadonlySet<string> =>
  new Set((map?.destinations ?? []).map((one) => one.id));

/**
 * Where a page was opened from, as native names its row: an entry, `site`,
 * `social-<network>` or `also-<index>`; on a map, a destination's id or
 * `<id>-<sub>` for one of its subpages.
 */
function origin(entry: HomePageV1, named: ReadonlySet<string>): Origin | null {
  const from = entry.entry === null ? null : fitId(entry.entry);
  if (from === null) return null;
  if (entry.slot === 0 && named.size) {
    if (named.has(from)) return { kind: "destination", id: from, sub: null };
    for (let at = from.lastIndexOf("-"); at > 0; at = from.lastIndexOf("-", at - 1)) {
      const id = from.slice(0, at);
      if (named.has(id)) return { kind: "destination", id, sub: from.slice(at + 1) || null };
    }
  }
  const also = /^also-(\d{1,2})$/u.exec(from);
  if (also) return Number(also[1]) < MAX_ALSO ? { kind: "result", result: also[1]! } : null;
  const slot = entry.slot;
  if (slot !== 0 && slot !== 1) return null;
  const place = String(slot);
  if (from === "site") return { kind: "site", place };
  const social = /^social-(\w+)$/u.exec(from)?.[1];
  if (social !== undefined)
    return network(social) ? { kind: "social", place, network: social } : null;
  return { kind: "row", place, row: from };
}

/**
 * The page of a search as Home names it: the tab's own title and icon while
 * it is open; once closed, the icon native holds for its host, if any.
 */
function page(
  entry: HomePageV1,
  id: string,
  tabs: ReadonlyMap<string, TabView>,
  marks: ReadonlyMap<string, IconRef>,
  named: ReadonlySet<string>,
  parent: string | null = null,
): Opened {
  const tab = entry.tab ? tabs.get(entry.tab) : undefined;
  const host = label(entry.host);
  return {
    id,
    title: clean(entry.open && tab ? tab.title : entry.title) || host,
    host,
    tab: entry.open && tab ? tab.id : null,
    from: origin(entry, named),
    parent,
    icon: (entry.open ? tab?.icon : null) ?? marks.get(host) ?? null,
    picture: fitPicture(entry.picture),
    preview: fitPreview(entry.preview),
  };
}

/** The icons native holds for a search's places and results, by host. */
function marksOf(search: HomeSearchV1_Serialize, map: MapState | null): Map<string, IconRef> {
  const marks = new Map<string, IconRef>();
  const keep = (host: string | undefined, ref: IconRef | null) => {
    const name = host ? label(host) : "";
    if (name && ref && !marks.has(name)) marks.set(name, ref);
  };
  for (const slot of [0, 1] as const) {
    const state = map?.places[slot];
    keep(
      state && state.kind !== "failed" ? state.place.host : undefined,
      fitIcon(search.places?.[slot]?.icon),
    );
  }
  (map?.first?.also ?? [])
    .slice(0, MAX_ALSO)
    .forEach((also, index) => keep(also.host, fitIcon(search.also?.[index]?.icon)));
  const held = search.destinations;
  for (const one of map?.destinations?.slice(0, MAX_DESTINATIONS) ?? [])
    if (held && typeof one?.id === "string" && Object.hasOwn(held, one.id))
      keep(typeof one.host === "string" ? one.host : undefined, fitIcon(held[one.id]?.icon));
  return marks;
}

/** How the search's results page stands on its map. */
function results(map: MapState | null, picture: string | null): ResultsPage {
  const base = { failure: null, organic: 0, picture };
  if (!map) return { ...base, state: "unmapped" };
  if (map.first)
    return {
      ...base,
      state: "read",
      organic: Math.max(0, Math.min(999, Math.trunc(map.first.organic) || 0)),
    };
  if (map.end === null && map.live) return { ...base, state: "reading" };
  return {
    ...base,
    state: "failed",
    failure: map.end?.kind === "failed" ? map.end.failure : "no_results",
  };
}

function icon(pages: readonly HomePageV1[], tabs: ReadonlyMap<string, TabView>): IconRef | null {
  for (const entry of pages) {
    const tab = entry.open && entry.tab ? tabs.get(entry.tab) : undefined;
    if (tab?.icon) return tab.icon;
  }
  return null;
}

export const MAX_KEPT_PAGES = 256;

/**
 * A search is drawn as a map once its destinations are named. Native that
 * names destinations says so by carrying their marks' field, and its searches
 * are maps from the start; a named site's place stands alone only when the
 * map ended without destinations. Older native keeps its place and compare trees.
 */
function drawsMap(search: HomeSearchV1_Serialize, map: MapState) {
  if (map.destinations !== null) return true;
  if (!("destinations" in search)) return false;
  if (search.kind !== "place" && search.kind !== "compare") return true;
  return map.live || map.places[0]?.kind !== "place";
}

/** How a search's map is admitted, once its code is fetched: v2's destinations, glances and lead. */
export type MapAdmission = (
  asked: Omit<
    MapSearch,
    | "kind"
    | "destinations"
    | "lead"
    | "place"
    | "state"
    | "failure"
    | "more"
    | "spread"
    | "social"
    | "light"
  >,
  search: HomeSearchV1_Serialize,
  map: MapState,
  placeOf: (slot: 0 | 1) => Place,
) => MapSearch;
let mapAdmission: MapAdmission | null = null;
export const admitMapsWith = (admission: MapAdmission) => {
  mapAdmission = admission;
};
export const admitsMaps = () => mapAdmission !== null;

export const rootPage = (page: HomeDeskPageV1) => page.parent === null && page.entry === null;

function keptPages(desk: HomeDeskV1 | null | undefined) {
  const searches = new Map<string, HomeDeskPageV1[]>();
  for (const page of desk?.pages.slice(0, MAX_KEPT_PAGES) ?? []) {
    if (!page.search || !fitId(page.id)) continue;
    const group = searches.get(page.search);
    if (group) group.push(page);
    else searches.set(page.search, [page]);
  }
  return searches;
}

/** One search as Home draws it, or null when there is nothing to draw for it. */
function entry(
  search: HomeSearchV1_Serialize,
  map: MapState | null,
  local: Local,
  now: number,
  kept: readonly HomeDeskPageV1[] | undefined,
): Entry | null {
  const id = fitId(search.id);
  if (!id) return null;
  const { at } = when(search.at_ms, now);
  const saved = kept?.filter((one) => search.kind === "address" || !rootPage(one)) ?? [];
  const savedTabs = new Set(saved.map((one) => one.tab));
  const pages = [
    ...saved.map((one) => ({ ...one, open: one.tab !== null })),
    ...search.pages
      .slice(0, MAX_PAGES)
      .filter((one) => !kept || (one.open && !savedTabs.has(one.tab))),
  ];
  const mark = icon(pages, local.tabs);
  const marks = marksOf(search, map);
  const named = namedOf(map);
  const shown = pages.map((one, index) =>
    page(
      one,
      saved[index]?.id ?? String(index),
      local.tabs,
      marks,
      named,
      fitId(saved[index]?.parent) ?? null,
    ),
  );
  if (search.kind === "address") {
    const first = pages[0];
    const host = label(first?.host || search.text);
    if (!host) return null;
    const one = first ? shown[0] : undefined;
    const title = one?.title ?? "";
    return {
      kind: "address",
      id,
      ...(saved[0] ? { page: saved[0].id } : {}),
      at,
      host,
      title: title === host ? "" : title,
      icon: mark,
      tab: one?.tab ?? null,
      picture: one?.picture ?? null,
      preview: one?.preview ?? null,
    } satisfies Address;
  }
  const asked = {
    id,
    text: clean(search.text),
    at,
    engine: search.engine ?? null,
    results: results(map, fitPicture(search.results_picture)),
    also: (map?.first?.also ?? []).slice(0, MAX_ALSO).map((also, index) => ({
      id: `${index}`,
      title: clean(also.title),
      host: label(also.host),
      kind: also.kind,
      icon:
        fitIcon(search.also?.[index]?.icon) ??
        shown.find((one) => one.from?.kind === "result" && one.from.result === `${index}`)?.icon ??
        null,
      picture:
        fitPicture(search.also?.[index]?.picture) ??
        shown.find((one) => one.from?.kind === "result" && one.from.result === `${index}`)
          ?.picture ??
        null,
      preview: fitPreview(search.also?.[index]?.preview),
    })),
    pages: shown,
  };
  if (!asked.text) return null;
  if (map && drawsMap(search, map))
    return (
      mapAdmission?.(asked, search, map, (slot) => place(search, map, slot, local, pages)) ?? null
    );
  if (search.kind === "place" && map)
    return { ...asked, kind: "place", place: place(search, map, 0, local, pages) };
  if (search.kind === "compare" && map) {
    const places = [
      place(search, map, 0, local, pages),
      place(search, map, 1, local, pages),
    ] as const;
    const left = new Set(places[0].rows.map((one) => one.id));
    const right = new Set(places[1].rows.map((one) => one.id));
    const pairs = (map.compare ?? [])
      .map((pair) => ({
        left: pair.left && left.has(pair.left) ? pair.left : null,
        right: pair.right && right.has(pair.right) ? pair.right : null,
      }))
      .filter((pair) => pair.left !== null || pair.right !== null)
      .slice(0, MAX_ROWS);
    return { ...asked, kind: "compare", places, pairs };
  }
  return { ...asked, kind: "pages" };
}

/** Home's model from native searches, newest first, grouped by the day each was asked. */
export function model(
  searches: readonly HomeSearchV1_Serialize[],
  maps: ReadonlyMap<string, MapState>,
  local: Local,
  now: number,
  desk?: HomeDeskV1 | null,
): HomeModel {
  const today = when(now, now).day;
  const days = new Map<string, Entry[]>();
  const kept = keptPages(desk);
  for (const search of searches.slice(0, MAX_SEARCHES)) {
    const drawn = entry(
      search,
      search.map ? (maps.get(search.id) ?? null) : null,
      local,
      now,
      desk ? (kept.get(search.id) ?? []) : undefined,
    );
    if (!drawn) continue;
    const day = when(search.at_ms, now).day;
    days.set(day, [...(days.get(day) ?? []), drawn]);
  }
  const keys = [...days.keys()]
    .filter((key) => key !== today)
    .sort()
    .reverse();
  return {
    today: { key: today, entries: days.get(today) ?? [] },
    earlier: keys.map((key): Day => ({ key, entries: days.get(key)! })),
  };
}

/** Home's model straight from a snapshot, with what the frame holds beside it. */
export function fromSnapshot(
  snapshot: HomeSnapshotV1_Serialize,
  local: Partial<Local> = {},
  now = Date.now(),
): HomeModel {
  const maps = new Map<string, MapState>();
  for (const search of snapshot.searches)
    if (search.map)
      maps.set(search.id, replay(search.map.changes, search.map.live, !!search.map.light));
  return model(
    snapshot.searches,
    maps,
    {
      unfolded: local.unfolded ?? new Set(),
      waiting: local.waiting ?? new Set(),
      refused: local.refused ?? new Map(),
      tabs: local.tabs ?? new Map(),
    },
    now,
    snapshot.desk,
  );
}
