/** Map search as native tells it: destinations, their glances and a reading. */
import type {
  HomeMarkV1,
  HomePageV1,
  HomeReadingV1,
  HomeSearchKindV1,
  HomeSearchV1_Serialize,
  MapChange_Serialize,
  MapDestination,
  MapFailure,
  MapGlance,
  MapReading,
  MapRun,
} from "$shared/ipc/bindings";
import { ended, first } from "./home-wire";

type Change = MapChange_Serialize;

export const dest = (
  id: string,
  rank: number,
  shape: Partial<Omit<MapDestination, "id" | "rank">> = {},
): MapDestination => ({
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

export const destinations = (seq: number, list: MapDestination[], more = false): Change => ({
  type: "destinations",
  seq,
  destinations: list,
  more,
});

const glanceOf = (shape: Partial<MapGlance> = {}): MapGlance => ({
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

export const glanced = (seq: number, id: string, shape: Partial<MapGlance> = {}): Change => ({
  type: "glance",
  seq,
  id,
  glance: glanceOf(shape),
});

export const glanceFailed = (seq: number, id: string, failure: MapFailure): Change => ({
  type: "glance_failed",
  seq,
  id,
  failure,
});

export const run = (text: string, shape: Partial<MapRun> = {}): MapRun => ({
  text,
  strong: false,
  emphasis: false,
  code: false,
  link: null,
  ...shape,
});

export const reading = (shape: Partial<MapReading> = {}): MapReading => ({
  title: "How the tide turns",
  site: "Tides",
  byline: "Ada Lane",
  published: "2026-11-02",
  minutes: 6,
  lead_picture: null,
  blocks: [
    { kind: "heading", level: 2, text: "The pull" },
    {
      kind: "paragraph",
      runs: [run("The moon pulls the sea "), run("twice a day", { strong: true })],
    },
    { kind: "list", ordered: false, items: [[run("Spring tides")], [run("Neap tides")]] },
    { kind: "rule" },
  ],
  truncated: false,
  ...shape,
});

export const readingEvent = (
  search: string,
  id: string,
  read: MapReading | null,
  failure: MapFailure | null = null,
): HomeReadingV1 => ({ map: `map-${search}`, search, id, reading: read, glance: null, failure });

type MapShape = {
  id?: string;
  text?: string;
  at?: number;
  kind?: HomeSearchKindV1;
  list?: MapDestination[];
  more?: boolean;
  glances?: Change[];
  live?: boolean;
  failure?: MapFailure | null;
  /** Marks of destinations, by id. */
  marks?: Record<string, HomeMarkV1>;
  pages?: HomePageV1[];
  /** Leave the map with only its first layer, before any destination is named. */
  reading?: boolean;
};

/** A map search as the snapshot holds it, changes in the order the stream told them. */
export function mapSearchWire(shape: MapShape = {}): HomeSearchV1_Serialize {
  const id = shape.id ?? "q-tides";
  const changes: Change[] = [first(1, null)];
  if (!shape.reading) changes.push(destinations(2, shape.list ?? [], shape.more ?? false));
  changes.push(...(shape.glances ?? []));
  const live = shape.live ?? false;
  if (!live) changes.push(ended(changes.length + 1, shape.failure ?? null));
  return {
    id,
    text: shape.text ?? "how tides work",
    at_ms: shape.at ?? Date.now(),
    kind: shape.kind ?? "other",
    engine: "google",
    results_open: false,
    map: {
      id: `map-${id}`,
      seq: changes.at(-1)?.seq ?? null,
      live,
      changes,
    },
    pages: shape.pages ?? [],
    destinations: shape.marks ?? null,
  };
}

/** Eight destinations of the kinds a broad question finds. */
export const TIDES: MapDestination[] = [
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
