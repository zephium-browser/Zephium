import type { Destination, MapSearch } from "$domain/home";
import type { MapBirth } from "./layout";
import { READING_BAND, SMALL } from "./size";

export type BranchKind =
  | "official"
  | "reviews"
  | "shops"
  | "videos"
  | "discussions"
  | "reference"
  | "recipes"
  | "events"
  | "places"
  | "apps"
  | "pages";

export type Gathered = { kind: BranchKind; members: Destination[] };

const SHOPS = new Set([
  "amazon",
  "walmart",
  "ebay",
  "etsy",
  "target",
  "bestbuy",
  "homedepot",
  "lowes",
  "ikea",
  "costco",
  "wayfair",
  "aliexpress",
  "alibaba",
  "temu",
  "newegg",
  "bhphotovideo",
  "argos",
  "currys",
  "johnlewis",
  "otto",
  "mediamarkt",
  "rakuten",
  "mercadolibre",
  "zalando",
  "overstock",
  "staples",
  "officedepot",
  "kohls",
  "macys",
  "nordstrom",
  "flipkart",
]);
const VIDEOS = new Set(["youtube", "youtu", "vimeo", "tiktok", "dailymotion", "twitch"]);
const DISCUSSIONS = new Set([
  "reddit",
  "quora",
  "stackexchange",
  "stackoverflow",
  "ycombinator",
  "forum",
  "forums",
  "community",
  "discourse",
]);
const REFERENCE = new Set(["wikipedia", "britannica", "wiktionary", "merriam-webster"]);

const REVIEW =
  /\b(?:best|reviews?|reviewed|tested|vs\.?|versus|compared|comparison|guide|picks|ranked|rated|top\s+\d+|how\s+to|buying|favou?rites?|of\s+choice|worth)\b/iu;
/** A headline about a price: news of a deal, written by a publication rather than sold by a shop. */
const DEAL = /\b(?:sales?|deals?|discounts?|prices?|\d+%\s*off)\b/iu;
/** A market quote names a price without being news of one. */
const QUOTE = /\b(?:stocks?|shares?|quotes?|nasdaq|nyse|ticker)\b/iu;
const SHOP = /\b(?:shop|store|buy\s+(?:now|online))\b/iu;

/** More branches than this and the lone destinations gather under More pages. */
const MOST_BRANCHES = 4;

/** The labels of a host but its last, which never names the site. */
const labelsOf = (host: string) => host.toLowerCase().split(".").slice(0, -1);
const hosted = (host: string, names: ReadonlySet<string>) =>
  labelsOf(host).some((label) => names.has(label));

/**
 * The branch a destination stands on, from what the results page said of it:
 * its kind, its site and its title. What its own page says later enriches the
 * node but never moves it, so a map never rearranges as it is read.
 */
export function branchOf(destination: Destination): BranchKind {
  const { kind, host, title } = destination;
  if (destination.official || kind === "official") return "official";
  if (kind === "video" || hosted(host, VIDEOS)) return "videos";
  if (kind === "discussion" || hosted(host, DISCUSSIONS)) return "discussions";
  if (kind === "recipe") return "recipes";
  if (kind === "event") return "events";
  if (kind === "place") return "places";
  if (kind === "software") return "apps";
  if (hosted(host, SHOPS)) return "shops";
  if (REVIEW.test(title)) return "reviews";
  if (kind === "product") return "shops";
  if (kind === "article") return "reviews";
  if (hosted(host, REFERENCE)) return "reference";
  if (SHOP.test(title)) return "shops";
  if (DEAL.test(title) && !QUOTE.test(title)) return "reviews";
  return "pages";
}

/**
 * A map's destinations gathered into branches by what they are, each in rank
 * order and the branches by the best rank inside them, the lead's first. A
 * small search, or one of a single kind, is one branch.
 */
export function gather(destinations: readonly Destination[], lead: string | null): Gathered[] {
  const first = destinations.find((one) => one.id === lead);
  const ordered = first ? [first, ...destinations.filter((one) => one !== first)] : destinations;
  const kinds = ordered.map((one) => (one === first ? "official" : branchOf(one)));
  if (ordered.length < SMALL || new Set(kinds).size === 1) {
    const kind = new Set(kinds).size === 1 ? kinds[0]! : "pages";
    return ordered.length ? [{ kind, members: [...ordered] }] : [];
  }
  const count = new Map<BranchKind, number>();
  for (const kind of kinds) count.set(kind, (count.get(kind) ?? 0) + 1);
  // Past a few branches, lone destinations join More pages rather than thin the tree.
  const folded = (kind: BranchKind) =>
    count.size > MOST_BRANCHES && kind !== "official" && count.get(kind) === 1 ? "pages" : kind;
  const branches = new Map<BranchKind, Destination[]>();
  ordered.forEach((one, n) => {
    const kind = folded(kinds[n]!);
    const members = branches.get(kind) ?? [];
    members.push(one);
    branches.set(kind, members);
  });
  return [...branches].map(([kind, members]) => ({ kind, members }));
}

/**
 * Where each map's trunk was born: a map first drawn while still reading
 * keeps the room its branches will need, so its root never moves as they arrive.
 */
export class Births {
  private readonly held = new Map<string, MapBirth>();
  private readonly reading = new Set<string>();

  forget(id: string) {
    this.held.delete(id);
    this.reading.delete(id);
  }

  of(search: MapSearch): MapBirth {
    const held = this.held.get(search.id);
    if (held) return held;
    if (!search.destinations.length) {
      if (search.state !== "reading") return { trunk: 0 };
      this.reading.add(search.id);
      return { trunk: READING_BAND / 2 };
    }
    const birth = { trunk: this.reading.has(search.id) ? READING_BAND / 2 : 0 };
    this.held.set(search.id, birth);
    return birth;
  }
}
