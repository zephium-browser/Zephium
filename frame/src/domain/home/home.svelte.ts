import { SvelteMap, SvelteSet } from "svelte/reactivity";
import {
  commands,
  type HomeInsideRefusalV1,
  type HomeMapChangedV1_Serialize,
  type MapEntry_Serialize,
  type MapTarget,
  type OperationReason,
} from "$shared/ipc/bindings";
import { events } from "$shared/ipc/native-events";
import { settle } from "$domain/operations";
import { tabs } from "$domain/tabs";
import { desks } from "$domain/desks";
import { admitsMaps, model as project, rootPage, type Local } from "./admit";
import { HomeFeed, type FeedState } from "./feed";
import type { HomeModel, Refusal } from "./model";

/** Why a request from Home did not go through, said to the person. */
export type Refused = "gone" | "busy" | "unavailable" | "failed";

let feed: FeedState = $state.raw({
  scope: null,
  searches: [],
  maps: new Map(),
  unavailable: false,
});
let now = $state(Date.now());
const unfolded = new SvelteSet<string>();
const waiting = new SvelteSet<string>();
const refused = new SvelteMap<string, Refusal>();
let users = 0;
let stopScope: (() => void) | null = null;
const releases: (() => void)[] = [];
/** Lets go of what is held beside the feed once the last host lets Home go. */
export const whenReleased = (release: () => void) => void releases.push(release);

/** A waiting mark yields to the first change that answers for its entry, or to the map's end. */
function settleWaits(touched: HomeMapChangedV1_Serialize | null) {
  if (!touched) return;
  const prefix = `${touched.search}/`;
  const change = touched.change;
  for (const key of [...waiting]) {
    if (!key.startsWith(prefix)) continue;
    const entry = key.slice(prefix.length);
    const answered =
      change.type === "end" ||
      (change.type === "opened" && change.id === entry) ||
      (change.type === "place" &&
        change.place.sections.some((one) => one.id === entry && !!one.read));
    if (answered) waiting.delete(key);
  }
}

const homeFeed = new HomeFeed(
  {
    snapshot: (open) =>
      commands.homeSnapshot([...open]) as ReturnType<typeof commands.homeSnapshot>,
    map: (search, map, light) =>
      commands.homeMap(search, map, light) as ReturnType<typeof commands.homeMap>,
    onMap: (listener) =>
      events.homeMapChanged.listen(({ payload }) =>
        listener(payload as HomeMapChangedV1_Serialize),
      ),
    onChanged: (listener) => events.homeChanged.listen(({ payload }) => listener(payload)),
  },
  (state, touched) => {
    if (
      state.scope !== feed.scope ||
      state.desk?.id !== feed.desk?.id ||
      state.searches !== feed.searches
    ) {
      const held = new Set(
        state.desk?.id === feed.desk?.id && state.scope === feed.scope
          ? state.searches.map((search) => search.id)
          : [],
      );
      for (const set of [unfolded, waiting])
        for (const key of [...set]) if (!held.has(key.split("/")[0]!)) set.delete(key);
      for (const key of [...refused.keys()]) if (!held.has(key.split("/")[0]!)) refused.delete(key);
    }
    settleWaits(touched);
    if (state.desk !== feed.desk || state.scope !== feed.scope) {
      desks.projectSummary(state.scope?.profile, state.desk?.summary ?? null);
    }
    now = Date.now();
    feed = state;
  },
);

let shown: { ids: readonly string[] }[] = [];
let showing = false;
/**
 * The searches a Home host draws open: their maps are held whole while it
 * does, every other one only as its chip and stack show it.
 */
export function showMaps(ids: readonly string[]): () => void {
  const host = { ids };
  shown = [...shown, host];
  queueShow();
  return () => {
    shown = shown.filter((one) => one !== host);
    queueShow();
  };
}

function queueShow() {
  if (showing) return;
  showing = true;
  queueMicrotask(() => {
    showing = false;
    homeFeed.show([...new Set(shown.flatMap((one) => one.ids))]);
  });
}

/** Home is drawn somewhere: native state is followed until the last one lets go. */
export function retain(): () => void {
  users++;
  if (users === 1) {
    void homeFeed.start();
    stopScope = $effect.root(() => {
      $effect(() => homeFeed.follow(tabs.profile()?.id ?? null, tabs.activeSpaceId()));
    });
  }
  let held = true;
  return () => {
    if (!held) return;
    held = false;
    users--;
    if (users > 0) return;
    stopScope?.();
    stopScope = null;
    homeFeed.stop();
    for (const release of releases) release();
    unfolded.clear();
    waiting.clear();
    refused.clear();
  };
}

const tabMap = $derived(new Map(tabs.tabs().map((tab) => [tab.id, tab] as const)));
const local: Local = {
  get unfolded() {
    return unfolded;
  },
  get waiting() {
    return waiting;
  },
  get refused() {
    return refused;
  },
  get tabs() {
    return tabMap;
  },
};
// Maps are admitted by code fetched the first time native names destinations.
let mapsAdmitted = $state(admitsMaps());
/** The fetched map code is in: maps are drawn from here on. */
export const mapsArrived = () => {
  mapsAdmitted = admitsMaps();
};
/** Native names destinations, so Home draws maps and needs their code. */
export const wantsMaps = () =>
  feed.searches.some((search) => !!search.map && "destinations" in search);
const drawn: HomeModel = $derived.by(() => {
  void mapsAdmitted;
  return project(feed.searches, feed.maps, local, now, feed.desk);
});

export const model = () => drawn;
export const emptyModel = (): HomeModel => ({
  today: { key: drawn.today.key, entries: [] },
  earlier: [],
});
export const matches = (profile: string, space: string, desk: string | null) =>
  feed.scope?.profile === profile && feed.scope.space === space && (feed.desk?.id ?? null) === desk;
/** The first answer for this scope has come back. */
export const ready = () => feed.scope !== null && (mapsAdmitted || !wantsMaps());

export const mapFor = (search: string) =>
  feed.searches.find((entry) => entry.id === search)?.map?.id;
export const deskId = () => feed.desk?.id ?? null;
/** What the path the person took is read from: the desk's pages, its searches and the tabs. */
export const pathSource = () => ({
  desk: feed.desk ?? null,
  searches: feed.searches,
  tabs: tabMap,
});
/** Whether Home still shows the scope and desk it showed when asked. */
export function watchScope(): () => boolean {
  const scope = feed.scope;
  const desk = deskId();
  return () => scope === feed.scope && desk === deskId();
}
export const savedRoot = (search: string) =>
  feed.desk?.pages.find((page) => page.search === search && rootPage(page))?.id;
export const isKeptPage = (search: string, id: string) =>
  feed.desk?.pages.some((page) => page.search === search && page.id === id) ?? false;

const searchMarks = $derived(
  new Map(
    feed.searches.map(
      (search) =>
        [search.id, search.failed ? "failed" : search.unsaved ? "unsaved" : null] as const,
    ),
  ),
);
export const searchMark = (search: string) =>
  desks.marks.get(search) ?? searchMarks.get(search) ?? null;

const reasonOf = (reason: OperationReason | undefined): Refused =>
  reason === "item_limit_reached" ? "busy" : reason === "home_search_unknown" ? "gone" : "failed";

/** Settles a request Home made, as the person is told: null when it went through. */
export async function run(
  admission: ReturnType<typeof commands.homeOpenResults>,
): Promise<Refused | null> {
  const scope = feed.scope;
  const desk = deskId();
  const current = desks.watch();
  const result = await settle(admission);
  if (scope !== feed.scope || desk !== deskId()) return null;
  if (current() && "disposition" in result && desks.observe(result.disposition)) return null;
  if (result.outcome === "applied" || result.outcome === "no_op" || result.outcome === "deferred")
    return null;
  return result.outcome === "rejected" ? reasonOf(result.disposition?.reason) : "failed";
}

/** Where `entry` stands in `search`: its place's slot, and the row itself when it is one. */
function find(
  search: string,
  entry: string,
): { slot: number; row: MapEntry_Serialize | null } | null {
  const map = feed.maps.get(search);
  if (!map) return null;
  for (const slot of [0, 1] as const) {
    const state = map.places[slot];
    if (state?.kind !== "place") continue;
    for (const row of state.place.sections) {
      if (row.id === entry) return { slot, row };
      if (row.children.some((child) => child.id === entry)) return { slot, row: null };
    }
  }
  return null;
}

/** Opens a page of a search full: a row, its site, a profile or another result. */
export function open(search: string, target: MapTarget, slot?: number) {
  const at = slot ?? (target.kind === "entry" ? (find(search, target.id)?.slot ?? null) : 0);
  if (at === null) return Promise.resolve<Refused | null>("unavailable");
  return run(commands.homeOpenTarget(search, at, target));
}

const insideRefusal = (refusal: HomeInsideRefusalV1 | null): Refusal =>
  refusal === "map_gone" ? "gone" : refusal === "too_many_waiting" ? "busy" : "unavailable";

/** Shows a row's inside: what is held at once, else it is read, the only time it is. */
export async function openInside(search: string, entry: string) {
  const key = `${search}/${entry}`;
  unfolded.add(key);
  refused.delete(key);
  const found = find(search, entry);
  const read = found?.row?.read;
  if (read === "read" || read === "queued" || waiting.has(key)) return;
  if (!found) {
    refused.set(key, "unavailable");
    return;
  }
  try {
    const answer = await commands.homeOpenInside(search, found.slot, entry);
    if (!unfolded.has(key)) return;
    if (answer.accepted) waiting.add(key);
    else refused.set(key, insideRefusal(answer.refusal));
  } catch {
    if (unfolded.has(key)) refused.set(key, "unavailable");
  }
}

export function foldInside(search: string, entry: string) {
  unfolded.delete(`${search}/${entry}`);
}

export const retryResults = (search: string) => run(commands.homeRetryResults(search));
export const openResults = (search: string) => run(commands.homeOpenResults(search));
export const forget = (search: string) => run(commands.homeForgetSearch(search));
