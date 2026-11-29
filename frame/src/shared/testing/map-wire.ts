/**
 * Map search v2 as native will tell it (stage 2 D.12.8): destinations, their
 * glances and a reading. Shared fixtures cannot read the domain's adapter, so
 * the shapes they build are spelled here; they come from the generated
 * bindings once those carry v2, as `home-wire.ts` takes v1's.
 */
import type { HomePageV1, MapChange_Serialize, MapFailure } from "$shared/ipc/bindings";
import { ended, first } from "./home-wire";

type Kind =
  | "page"
  | "article"
  | "video"
  | "discussion"
  | "product"
  | "recipe"
  | "event"
  | "place"
  | "software"
  | "official";
type Failure = MapFailure | "offline";

type Destination = {
  id: string;
  rank: number;
  kind: Kind;
  title: string;
  host: string;
  site: string;
  official: boolean;
  snippet: string | null;
  subpages: { id: string; label: string }[];
};

type Fact =
  | { type: "price"; amount: string; currency: string }
  | { type: "price_range"; low: string; high: string; currency: string }
  | { type: "rating"; tenths: number; count: number | null }
  | { type: "duration"; seconds: number }
  | { type: "date"; which: "published" | "starts" | "updated"; date: string }
  | { type: "location" | "author" | "version"; value: string }
  | { type: "in_stock"; value: boolean };

type Glance = {
  title: string | null;
  site: string | null;
  text: string | null;
  text_source: "description" | "lead";
  published: string | null;
  author: string | null;
  kind: Kind | null;
  facts: Fact[];
  picture: boolean;
  readable: boolean;
};

type Change =
  | { type: "destinations"; seq: number; destinations: Destination[]; more: boolean }
  | { type: "glance"; seq: number; id: string; glance: Glance }
  | { type: "glance_failed"; seq: number; id: string; failure: Failure };

type Run = { text: string; strong: boolean; emphasis: boolean; code: boolean; link: number | null };

type Block =
  | { type: "heading"; level: number; text: string }
  | { type: "paragraph" | "quote"; runs: Run[] }
  | { type: "list"; ordered: boolean; items: Run[][] }
  | { type: "code"; text: string; language: string | null }
  | {
      type: "image";
      index: number;
      alt: string | null;
      caption: string | null;
      ratio_milli: number | null;
    }
  | { type: "table"; header: string[]; rows: string[][] }
  | { type: "rule" };

type Reading = {
  title: string;
  site: string;
  byline: string | null;
  published: string | null;
  minutes: number;
  lead_picture: number | null;
  blocks: Block[];
  truncated: boolean;
};

export const dest = (
  id: string,
  rank: number,
  shape: Partial<Omit<Destination, "id" | "rank">> = {},
): Destination => ({
  id,
  rank,
  kind: "page",
  title: `Page ${id}`,
  host: `${id}.example.org`,
  site: `${id[0]!.toUpperCase()}${id.slice(1)}`,
  official: false,
  snippet: null,
  subpages: [],
  ...shape,
});

export const destinations = (seq: number, list: Destination[], more = false): Change => ({
  type: "destinations",
  seq,
  destinations: list,
  more,
});

const glanceOf = (shape: Partial<Glance> = {}): Glance => ({
  title: null,
  site: null,
  text: null,
  text_source: "description",
  published: null,
  author: null,
  kind: null,
  facts: [],
  picture: false,
  readable: true,
  ...shape,
});

export const glanced = (seq: number, id: string, shape: Partial<Glance> = {}): Change => ({
  type: "glance",
  seq,
  id,
  glance: glanceOf(shape),
});

export const glanceFailed = (seq: number, id: string, failure: Failure): Change => ({
  type: "glance_failed",
  seq,
  id,
  failure,
});

export const run = (text: string, shape: Partial<Run> = {}): Run => ({
  text,
  strong: false,
  emphasis: false,
  code: false,
  link: null,
  ...shape,
});

export const reading = (shape: Partial<Reading> = {}): Reading => ({
  title: "How the tide turns",
  site: "Tides",
  byline: "Ada Lane",
  published: "2026-11-02",
  minutes: 6,
  lead_picture: null,
  blocks: [
    { type: "heading", level: 2, text: "The pull" },
    {
      type: "paragraph",
      runs: [run("The moon pulls the sea "), run("twice a day", { strong: true })],
    },
    { type: "list", ordered: false, items: [[run("Spring tides")], [run("Neap tides")]] },
    { type: "rule" },
  ],
  truncated: false,
  ...shape,
});

export const readingEvent = (
  search: string,
  id: string,
  read: Reading | null,
  failure: Failure | null = null,
) => ({ search, id, reading: read, failure });

type MapShape = {
  id?: string;
  text?: string;
  at?: number;
  kind?: "place" | "compare" | "other" | "address";
  list?: Destination[];
  more?: boolean;
  glances?: Change[];
  live?: boolean;
  failure?: MapFailure | null;
  marks?: { picture?: string; card_picture?: string; colour?: string }[];
  pages?: HomePageV1[];
  /** Leave the map with only its first layer, before any destination is named. */
  reading?: boolean;
};

/** A map search as the snapshot holds it, changes in the order the stream told them. */
export function mapSearchWire(shape: MapShape = {}) {
  const id = shape.id ?? "q-tides";
  const changes: (MapChange_Serialize | Change)[] = [first(1, null)];
  if (!shape.reading) changes.push(destinations(2, shape.list ?? [], shape.more ?? false));
  changes.push(...(shape.glances ?? []));
  const live = shape.live ?? false;
  if (!live) changes.push(ended(changes.length + 1, shape.failure ?? null));
  return {
    id,
    text: shape.text ?? "how tides work",
    at_ms: shape.at ?? Date.now(),
    kind: shape.kind ?? "other",
    engine: "google" as const,
    results_open: false,
    map: {
      id: `map-${id}`,
      seq: changes.at(-1)?.seq ?? null,
      live,
      changes: changes as MapChange_Serialize[],
    },
    pages: shape.pages ?? [],
    destinations: shape.marks ?? null,
  };
}

/** Eight destinations of the kinds a broad question finds. */
export const TIDES: Destination[] = [
  dest("noaa", 0, {
    title: "Tides and water levels",
    site: "NOAA",
    host: "noaa.gov",
    official: true,
    kind: "official",
    subpages: [
      { id: "s1", label: "Tide predictions" },
      { id: "s2", label: "What causes tides" },
      { id: "s3", label: "Tidal currents" },
    ],
  }),
  dest("britannica", 1, {
    title: "Tide | Definition, causes and types",
    site: "Britannica",
    host: "britannica.com",
    kind: "article",
    snippet: "Tide, any of the cyclic deformations of one astronomical body.",
  }),
  dest("khan", 2, { title: "Tides explained", site: "Khan Academy", host: "khanacademy.org" }),
  dest("yt1", 3, {
    title: "Why are there two tides a day?",
    site: "YouTube",
    host: "youtube.com",
    kind: "video",
  }),
  dest("reddit", 4, {
    title: "ELI5: how do tides work?",
    site: "Reddit",
    host: "reddit.com",
    kind: "discussion",
  }),
  dest("nasa", 5, { title: "Tides | NASA Science", site: "NASA", host: "science.nasa.gov" }),
  dest("wiki", 6, { title: "Tide", site: "Wikipedia", host: "en.wikipedia.org" }),
  dest("yt2", 7, {
    title: "Tides in ten minutes",
    site: "YouTube",
    host: "youtube.com",
    kind: "video",
  }),
];
