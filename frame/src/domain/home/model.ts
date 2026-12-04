import type {
  IconRef,
  MapAlsoKind,
  MapFailure,
  MapKind,
  MapNetwork,
  SearchEngine,
} from "$shared/ipc/bindings";

export type { MapKind };

/**
 * A picture of a page: a media address native serves to this frame and to
 * nothing else. It is a cache, never data; absent until native has one.
 */
export type Picture = string;

/**
 * Home as it is drawn, projected from native state. Everything here is
 * page-derived and untrusted: it is shown as text and never acted on. Nothing
 * holds an address; opening anything names ids, which native resolves.
 */

/** A section named by its page, and nothing more. */
export type Section = { id: string; label: string };

/**
 * Why a page or a place could not be read, said to the person: the engine's
 * reason, or "gone" when the search's map has ended and it has to be asked
 * again, or "busy" when too many reads already wait.
 */
export type Refusal = MapFailure | "gone" | "busy";

/** A row's inside: being read, read, or refused. Absent until the person opens it. */
export type Inside =
  | { state: "opening" }
  | { state: "open"; rows: readonly Row[]; more: boolean }
  | { state: "refused"; reason: Refusal };

export type Row = {
  id: string;
  label: string;
  /** Shown beside the label when the page is on another host. */
  host: string | null;
  /** Its own links already held, shown on hover only. */
  known: readonly Section[];
  /** Its inside can be read on demand. */
  opens: boolean;
  /** A site's menu with no page of its own: its inside is what is already held. */
  menu: boolean;
  inside: Inside | null;
  /** The person opened this page from Home. */
  opened: boolean;
};

export type Place = {
  /** The place's slot in its search: "0", or "1" for a comparison's second. */
  id: string;
  title: string;
  host: string;
  /** Arriving while the map still reads it; failed when nothing could be read. */
  state: "arriving" | "settled" | "failed";
  /** Too little to read for a card, as the engine judged it: drawn as one line. */
  thin: boolean;
  failure: MapFailure | null;
  rows: readonly Row[];
  /** The rest of the known sections, shown without a request. */
  more: readonly Section[];
  actions: readonly Section[];
  social: readonly MapNetwork[];
  /** The row the person asked for, selected when the card draws. */
  asked: string | null;
  /** The site's icon when native holds one; else its letter is drawn. */
  icon: IconRef | null;
  picture: Picture | null;
};

export type Also = {
  id: string;
  title: string;
  host: string;
  kind: MapAlsoKind;
  icon: IconRef | null;
  picture: Picture | null;
  preview?: Picture | null;
};

/** Where on a search's tree a page was opened from. */
export type Origin =
  | { kind: "row"; place: string; row: string }
  | { kind: "site"; place: string }
  | { kind: "social"; place: string; network: MapNetwork }
  | { kind: "result"; result: string }
  | { kind: "destination"; id: string; sub: string | null };

/** A page opened from a search; `tab` names it while it is open. */
export type Opened = {
  id: string;
  title: string;
  host: string;
  tab: string | null;
  /** Null when it was opened from the results page itself, or nothing says where. */
  from: Origin | null;
  /** The kept page it was opened from, by link or into a new tab; null for one opened from the map. */
  parent: string | null;
  icon: IconRef | null;
  picture: Picture | null;
  preview?: Picture | null;
};

/**
 * The search's results page as the map read it: still being read, read, or
 * not readable for a reason; "unmapped" when no map reads it at all.
 */
export type ResultsPage = {
  state: "reading" | "read" | "failed" | "unmapped";
  failure: MapFailure | null;
  /** How many results the page held past the official site. */
  organic: number;
  picture: Picture | null;
};

type Pair = { left: string | null; right: string | null };

export type Fact =
  | { kind: "price"; amount: string; currency: string }
  | { kind: "price_range"; low: string; high: string; currency: string }
  | { kind: "rating"; tenths: number; count: number | null }
  | { kind: "duration"; seconds: number }
  | { kind: "date"; which: "published" | "starts" | "updated"; date: string }
  | { kind: "location" | "author" | "version"; text: string }
  | { kind: "in_stock"; value: boolean };

/** What a destination's own page said of itself, read cookieless; never generated. */
export type Glance = {
  title: string | null;
  site: string | null;
  text: string | null;
  source: "description" | "lead";
  /** YYYY-MM-DD. */
  published: string | null;
  author: string | null;
  kind: MapKind | null;
  facts: readonly Fact[];
  picture: boolean;
  readable: boolean;
};

export type Destination = {
  id: string;
  rank: number;
  kind: MapKind;
  title: string;
  host: string;
  site: string;
  official: boolean;
  /** The engine's words for it, shown only when its own page could not be read. */
  snippet: string | null;
  subpages: readonly Section[];
  glance: Glance | "reading" | { failed: Refusal };
  icon: IconRef | null;
  /** The icon's dominant colour, `#rrggbb`, for the composed plate. */
  colour: string | null;
  picture: Picture | null;
  card: Picture | null;
  /** Opened from the map; `tab` names its page while it is open. */
  opened: { tab: string | null } | null;
  /** Opened subpages, by id, with their page while it is open. */
  subs: ReadonlyMap<string, string | null>;
};

type Asked = {
  id: string;
  text: string;
  /** Minutes after the day's midnight, in the person's own time. */
  at: number;
  engine: SearchEngine | null;
  results: ResultsPage;
  also: readonly Also[];
  /** Pages opened from the search, each on the branch it came from. */
  pages: readonly Opened[];
};

export type MapSearch = Asked & {
  kind: "map";
  destinations: readonly Destination[];
  /** The destination drawn large, when the query names its site. */
  lead: string | null;
  /** The lead's own place, read deeper, whose sections are its subpages. */
  place: Place | null;
  state: "reading" | "arriving" | "settled" | "failed";
  failure: Refusal | null;
  /** More destinations are being read from a second results page. */
  more: boolean;
  /** A page the person spread: its links, not an engine's results. */
  spread: boolean;
  /** The named site's own profiles elsewhere, as the results and its pages name them. */
  social: readonly MapNetwork[];
  /** Held only as its chip and stack show it: drawn open once native sends it whole. */
  light: boolean;
};

export type Search =
  | MapSearch
  | (Asked & { kind: "place"; place: Place })
  | (Asked & { kind: "compare"; places: readonly [Place, Place]; pairs: readonly Pair[] })
  | (Asked & { kind: "pages" });

export type Address = {
  kind: "address";
  id: string;
  page?: string;
  at: number;
  host: string;
  title: string;
  icon: IconRef | null;
  /** The page's tab while it is open. */
  tab: string | null;
  picture: Picture | null;
  preview?: Picture | null;
};

export type Entry = Search | Address;

/** A day of searches, newest first, keyed by its local date. */
export type Day = { key: string; entries: readonly Entry[] };

export type HomeModel = { today: Day; earlier: readonly Day[] };

export const MAX_SEARCHES = 32;
export const MAX_ROWS = 12;
export const MAX_MORE = 20;
export const MAX_CHILDREN = 12;
export const MAX_ACTIONS = 4;
export const MAX_ALSO = 8;
export const MAX_SOCIAL = 10;

const NETWORKS: Readonly<Record<MapNetwork, true>> = {
  twitter: true,
  git_hub: true,
  you_tube: true,
  linked_in: true,
  discord: true,
  reddit: true,
  mastodon: true,
  bluesky: true,
  instagram: true,
  facebook: true,
};
export const network = (name: unknown): name is MapNetwork =>
  typeof name === "string" && Object.hasOwn(NETWORKS, name);
export const MAX_PAGES = 24;
export const MAX_KNOWN = 8;
export const MAX_DESTINATIONS = 20;
export const MAX_SUBPAGES = 8;
export const MAX_FACTS = 6;
/** Text past this is cut; a row's label is cut shorter still. */
export const MAX_TEXT = 300;
export const MAX_LABEL = 120;
const MAX_ID = 64;

// Controls and the characters that reorder text around them are never shown.
const HIDDEN = /[\p{Cc}؜‎‏‪-‮⁦-⁩]/gu;

/** Page text made fit to show: no control or reordering characters, one line, bounded. */
export function clean(text: string, limit = MAX_TEXT): string {
  const flat = String(text).replace(HIDDEN, " ").replace(/\s+/gu, " ").trim();
  const chars = Array.from(flat);
  return chars.length > limit
    ? `${chars
        .slice(0, limit - 1)
        .join("")
        .trimEnd()}…`
    : flat;
}

/** Native names no picture or icon longer than this. */
export const MAX_PICTURE = 512;
const MAX_ICON_ORIGIN = 512;
const MAX_ICON_REVISION = 64;
const PICTURE =
  /^(?:(?:zephium-preview:\/\/localhost|http:\/\/zephium-preview\.localhost)\/home|(?:zephium-media:\/\/localhost|http:\/\/zephium-media\.localhost)\/desk)(?:\/[\w-]+){3}\?v=\d{1,20}$/u;

const PREVIEW =
  /^(?:zephium-media:\/\/localhost|http:\/\/zephium-media\.localhost)\/link\/[\w-]+\/[\w-]+\/[1-9]\d{0,19}$/u;

export const fitPreview = (value: unknown): Picture | null =>
  typeof value === "string" && value.length <= MAX_PICTURE && PREVIEW.test(value) ? value : null;

/** A picture's address as native wrote it, or null for anything else. */
export const fitPicture = (value: unknown): Picture | null =>
  typeof value === "string" && value.length <= MAX_PICTURE && PICTURE.test(value) ? value : null;

/** An icon's name as native wrote it, bounded; its pixels arrive on their own. */
export function fitIcon(value: IconRef | null | undefined): IconRef | null {
  if (!value || typeof value !== "object") return null;
  const { origin, revision } = value;
  return typeof origin === "string" &&
    typeof revision === "string" &&
    origin.length > 0 &&
    origin.length <= MAX_ICON_ORIGIN &&
    revision.length > 0 &&
    revision.length <= MAX_ICON_REVISION
    ? { origin, revision }
    : null;
}

/** An id fit to key by: bounded, printable, and never an address. */
export const fitId = (id: unknown): string | null =>
  typeof id === "string" && id.length > 0 && id.length <= MAX_ID && /^[\w.:-]+$/u.test(id)
    ? id
    : null;
