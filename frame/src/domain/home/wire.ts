import {
  commands,
  type HomeMarkV1,
  type HomeSearchV1_Serialize,
  type MapChange_Serialize,
  type MapFailure,
  type MapTarget,
  type OperationAdmission,
} from "$shared/ipc/bindings";

/*
 * Map search wire v2 (stage 2 spec D.12.8), declared here until the generated
 * bindings carry it. Switching over replaces this file's types with re-exports
 * from `$shared/ipc/bindings` and its calls with the generated commands.
 */

export type MapFailureV2 = MapFailure | "offline";

export type MapKind =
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

type MapSub = { id: string; label: string };

export type MapDestination = {
  id: string;
  rank: number;
  kind: MapKind;
  title: string;
  host: string;
  site: string;
  official: boolean;
  snippet: string | null;
  subpages: MapSub[];
};

type MapTextSource = "description" | "lead";

export type MapFact =
  | { type: "price"; amount: string; currency: string }
  | { type: "price_range"; low: string; high: string; currency: string }
  | { type: "rating"; tenths: number; count: number | null }
  | { type: "duration"; seconds: number }
  | { type: "date"; which: "published" | "starts" | "updated"; date: string }
  | { type: "location"; value: string }
  | { type: "author"; value: string }
  | { type: "in_stock"; value: boolean }
  | { type: "version"; value: string };

export type MapGlance = {
  title: string | null;
  site: string | null;
  text: string | null;
  text_source: MapTextSource;
  published: string | null;
  author: string | null;
  kind: MapKind | null;
  facts: MapFact[];
  picture: boolean;
  readable: boolean;
};

type MapChangeV2 =
  | { type: "destinations"; seq: number; destinations: MapDestination[]; more: boolean }
  | { type: "glance"; seq: number; id: string; glance: MapGlance }
  | { type: "glance_failed"; seq: number; id: string; failure: MapFailureV2 };

export type MapChangeWire = MapChange_Serialize | MapChangeV2;

export type MapTargetV2 =
  MapTarget | { kind: "destination"; id: string } | { kind: "sub"; id: string; sub: string };

type HomeMarkV2 = HomeMarkV1 & { card_picture?: string | null; colour?: string | null };

/** A search as v2 names its destinations' marks: by rank, as `places` by slot. */
export type HomeSearchV2 = HomeSearchV1_Serialize & { destinations?: HomeMarkV2[] | null };

export type MapRun = {
  text: string;
  strong: boolean;
  emphasis: boolean;
  code: boolean;
  link: number | null;
};

export type MapBlock =
  | { type: "heading"; level: number; text: string }
  | { type: "paragraph"; runs: MapRun[] }
  | { type: "list"; ordered: boolean; items: MapRun[][] }
  | { type: "quote"; runs: MapRun[] }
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

export type MapReading = {
  title: string;
  site: string;
  byline: string | null;
  published: string | null;
  minutes: number;
  lead_picture: number | null;
  blocks: MapBlock[];
  truncated: boolean;
};

type HomeReadAdmissionV1 = { accepted: boolean; refusal: string | null };

export type HomeReadingV1 = {
  search: string;
  id: string;
  reading: MapReading | null;
  failure: MapFailureV2 | null;
};

type MapCommands = {
  homeOpenTargetBehind: (search: string, target: MapTargetV2) => Promise<OperationAdmission>;
  homeMapRead: (search: string, id: string) => Promise<HomeReadAdmissionV1>;
  homeMapReadingImage: (search: string, id: string, index: number) => Promise<string | null>;
  homeMapReadingLink: (
    search: string,
    id: string,
    link: number,
    background: boolean,
  ) => Promise<OperationAdmission>;
  homeKeepDestination: (search: string, id: string) => Promise<OperationAdmission>;
};

const native = commands as unknown as Partial<MapCommands>;
const missing = (): Promise<never> => Promise.reject(new Error("map command unavailable"));

const READING_EVENT = "zephium:home-map-reading";

export const mapWire = {
  open: (search: string, target: MapTargetV2, background: boolean) =>
    background
      ? (native.homeOpenTargetBehind?.(search, target) ?? missing())
      : commands.homeOpenTarget(search, 0, target as MapTarget),
  read: (search: string, id: string) => native.homeMapRead?.(search, id) ?? missing(),
  image: (search: string, id: string, index: number) =>
    native.homeMapReadingImage?.(search, id, index) ?? missing(),
  link: (search: string, id: string, link: number, background: boolean) =>
    native.homeMapReadingLink?.(search, id, link, background) ?? missing(),
  keep: (search: string, id: string) => native.homeKeepDestination?.(search, id) ?? missing(),
  onReading(listener: (reading: HomeReadingV1) => void): () => void {
    const handler = (event: Event) => listener((event as CustomEvent<HomeReadingV1>).detail);
    window.addEventListener(READING_EVENT, handler);
    return () => window.removeEventListener(READING_EVENT, handler);
  },
};
