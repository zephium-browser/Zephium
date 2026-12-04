import type { MapState } from "./fold";
import {
  clean,
  fitIcon,
  fitId,
  fitPicture,
  MAX_DESTINATIONS,
  MAX_FACTS,
  MAX_LABEL,
  MAX_SUBPAGES,
  MAX_SOCIAL,
  MAX_TEXT,
  network,
  type Destination,
  type Fact,
  type Glance,
  type MapSearch,
  type Opened,
  type Place,
} from "./model";
import type {
  HomeSearchV1_Serialize,
  MapDestination,
  MapFact,
  MapGlance,
  MapKind,
  MapNetwork,
} from "$shared/ipc/bindings";

const label = (text: string) => clean(text, MAX_LABEL);

const KINDS: Readonly<Record<MapKind, true>> = {
  page: true,
  article: true,
  video: true,
  discussion: true,
  product: true,
  recipe: true,
  event: true,
  place: true,
  software: true,
  official: true,
};
const mapKind = (value: unknown): MapKind | null =>
  typeof value === "string" && Object.hasOwn(KINDS, value) ? (value as MapKind) : null;

/** Page text that names an address is never shown: it is dropped, not cut. */
export const addressShaped = (text: string) =>
  /[a-z][\w+.-]*:\/\/|^(?:www\.)|^[\w-]+(?:\.[\w-]+)+\/\S/iu.test(text);

const said = (text: unknown, limit = MAX_TEXT): string | null => {
  if (typeof text !== "string") return null;
  const shown = clean(text, limit);
  return shown && !addressShaped(shown) ? shown : null;
};

/** A host to show beside a title: a name and nothing that could be followed. */
const hostName = (text: unknown): string => {
  const shown = typeof text === "string" ? label(text).toLowerCase() : "";
  return /^[\p{L}\p{N}](?:[\p{L}\p{N}-]*[\p{L}\p{N}])?(?:\.[\p{L}\p{N}](?:[\p{L}\p{N}-]*[\p{L}\p{N}])?)+$/u.test(
    shown,
  )
    ? shown
    : "";
};

const DECIMAL = /^\d{1,9}(?:\.\d{1,4})?$/u;
const CURRENCY = /^[A-Z]{3}$/u;
const DATE = /^(\d{4})-(\d{2})-(\d{2})$/u;

export function fitDate(value: unknown): string | null {
  if (typeof value !== "string") return null;
  const parts = DATE.exec(value);
  if (!parts) return null;
  const [year, month, day] = [Number(parts[1]), Number(parts[2]), Number(parts[3])];
  const date = new Date(Date.UTC(year, month - 1, day));
  return year >= 1990 &&
    year <= 2100 &&
    date.getUTCMonth() === month - 1 &&
    date.getUTCDate() === day
    ? value
    : null;
}

const count = (value: unknown, most: number) =>
  typeof value === "number" && Number.isInteger(value) && value >= 0 && value <= most
    ? value
    : null;

function fact(wire: MapFact): Fact | null {
  if (!wire || typeof wire !== "object") return null;
  switch (wire.kind) {
    case "price":
      return DECIMAL.test(wire.amount) && CURRENCY.test(wire.currency) && Number(wire.amount) > 0
        ? { kind: "price", amount: wire.amount, currency: wire.currency }
        : null;
    case "price_range":
      return DECIMAL.test(wire.low) &&
        DECIMAL.test(wire.high) &&
        CURRENCY.test(wire.currency) &&
        Number(wire.low) < Number(wire.high)
        ? { kind: "price_range", low: wire.low, high: wire.high, currency: wire.currency }
        : null;
    case "rating": {
      const tenths = count(wire.tenths, 50);
      return tenths === null
        ? null
        : { kind: "rating", tenths, count: wire.count === null ? null : count(wire.count, 1e9) };
    }
    case "duration": {
      const seconds = count(wire.seconds, 48 * 3600);
      return seconds ? { kind: "duration", seconds } : null;
    }
    case "date": {
      const date = fitDate(wire.date);
      return date &&
        (wire.which === "published" || wire.which === "starts" || wire.which === "updated")
        ? { kind: "date", which: wire.which, date }
        : null;
    }
    case "location":
    case "author":
    case "version": {
      const text = said(wire.value, 80);
      return text ? { kind: wire.kind, text } : null;
    }
    case "in_stock":
      return typeof wire.value === "boolean" ? { kind: "in_stock", value: wire.value } : null;
    default:
      return null;
  }
}

function glance(wire: MapGlance): Glance {
  return {
    title: said(wire.title),
    site: said(wire.site, MAX_LABEL),
    text: said(wire.text),
    source: wire.text_source === "lead" ? "lead" : "description",
    published: fitDate(wire.published),
    author: said(wire.author, 80),
    kind: mapKind(wire.kind),
    facts: (Array.isArray(wire.facts) ? wire.facts : [])
      .flatMap((one) => fact(one) ?? [])
      .slice(0, MAX_FACTS),
    picture: wire.picture === true,
    readable: wire.readable === true,
  };
}

const COLOUR = /^#[0-9a-f]{6}$/iu;

function destination(
  wire: MapDestination,
  index: number,
  search: HomeSearchV1_Serialize,
  map: MapState,
  pages: readonly Opened[],
  requested?: ReadonlyMap<string, MapGlance>,
): Destination | null {
  const id = fitId(wire?.id);
  const host = hostName(wire?.host);
  if (!id || !host) return null;
  const marks = search.destinations;
  const mark = marks && Object.hasOwn(marks, id) ? marks[id] : undefined;
  const read = requested?.get(`${search.map?.id}/${id}`) ?? map.glances.get(id);
  const failed = map.glanceFailed.get(id);
  const ended = map.end !== null || !map.live;
  const from = pages.filter((one) => one.from?.kind === "destination" && one.from.id === id);
  const page = from.find((one) => one.from?.kind === "destination" && one.from.sub === null);
  const subs = new Map<string, string | null>();
  for (const one of from)
    if (one.from?.kind === "destination" && one.from.sub !== null)
      subs.set(one.from.sub, subs.get(one.from.sub) ?? one.tab);
  return {
    id,
    rank: index,
    kind: mapKind(wire.kind) ?? "page",
    title: said(wire.title) ?? host,
    host,
    site: said(wire.site, MAX_LABEL) ?? host,
    official: wire.official === true,
    snippet: said(wire.snippet),
    subpages: (Array.isArray(wire.subpages) ? wire.subpages : [])
      .flatMap((one) => {
        const sub = fitId(one?.id);
        const text = said(one?.label, MAX_LABEL);
        return sub && text ? [{ id: sub, label: text }] : [];
      })
      .slice(0, MAX_SUBPAGES),
    glance: read
      ? glance(read)
      : failed
        ? { failed }
        : ended
          ? { failed: "unreadable" }
          : "reading",
    icon: fitIcon(mark?.icon),
    colour:
      typeof mark?.colour === "string" && COLOUR.test(mark.colour)
        ? mark.colour.toLowerCase()
        : null,
    picture: fitPicture(mark?.picture),
    card: fitPicture(mark?.card_picture),
    opened: page || from.length ? { tab: page?.tab ?? null } : null,
    subs,
  };
}

/** The named site's profiles: from its read place, the results page, then its own page; once each. */
function socialOf(map: MapState, place: Place | null, own: MapGlance | undefined): MapNetwork[] {
  const all = [
    ...(place?.state === "failed" ? [] : (place?.social ?? [])),
    ...(map.first?.social ?? []),
    ...(Array.isArray(own?.social) ? own.social : []),
  ];
  return [...new Set(all.filter(network))].slice(0, MAX_SOCIAL);
}

export function mapSearch(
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
  requested?: ReadonlyMap<string, MapGlance>,
): MapSearch {
  const seen = new Set<string>();
  const destinations = (map.destinations ?? [])
    .slice(0, MAX_DESTINATIONS)
    .flatMap((wire, index) => {
      const one = destination(wire, index, search, map, asked.pages, requested);
      if (!one || seen.has(one.id)) return [];
      seen.add(one.id);
      return [one];
    })
    .map((one, rank) => ({ ...one, rank }));
  const named = search.kind === "place" || search.kind === "compare";
  const lead = named
    ? (destinations.find((one) => one.official) ?? null)
    : destinations[0]?.official
      ? destinations[0]
      : null;
  const place = lead && named ? placeOf(0) : null;
  const ended = map.end !== null || !map.live;
  const failure = map.end?.kind === "failed" ? map.end.failure : null;
  let state: MapSearch["state"];
  if (destinations.length) state = ended ? "settled" : "arriving";
  else if (!ended) state = "reading";
  else state = "failed";
  return {
    ...asked,
    kind: "map",
    destinations,
    lead: lead?.id ?? null,
    place: place && place.state !== "failed" ? place : null,
    state,
    failure:
      state !== "failed"
        ? null
        : (failure ?? (map.first && map.first.organic > 0 ? "missing" : "no_results")),
    more: !ended && map.more,
    spread: search.kind === "spread",
    light: map.light,
    social: lead
      ? socialOf(
          map,
          place,
          requested?.get(`${search.map?.id}/${lead.id}`) ?? map.glances.get(lead.id),
        )
      : [],
  };
}
