import * as m from "$shared/i18n/messages";
import { getLocale } from "$shared/i18n/runtime";
import type { Destination, Fact, Glance, MapKind, MapSearch } from "$domain/home";
import type { SearchEngine } from "$shared/ipc/bindings";
import type { BranchKind } from "./branches";

const KIND_WORD: Record<MapKind, () => string> = {
  page: m.map_kind_page,
  article: m.map_kind_article,
  video: m.map_kind_video,
  discussion: m.map_kind_discussion,
  product: m.map_kind_product,
  recipe: m.map_kind_recipe,
  event: m.map_kind_event,
  place: m.map_kind_place,
  software: m.map_kind_software,
  official: m.map_kind_official,
};

const BRANCH_WORD: Record<BranchKind, () => string> = {
  official: m.map_branch_official,
  reviews: m.map_branch_reviews,
  shops: m.map_branch_shops,
  videos: m.map_branch_videos,
  discussions: m.map_branch_discussions,
  reference: m.map_branch_reference,
  recipes: m.map_branch_recipes,
  events: m.map_branch_events,
  places: m.map_branch_places,
  apps: m.map_branch_apps,
  pages: m.map_branch_more,
};

/** What a branch is called over its cable; the only branch of plain pages is just "Pages". */
export const branchLabel = (branch: { kind: BranchKind; only: boolean }) =>
  branch.kind === "pages" && branch.only ? m.map_branch_pages() : BRANCH_WORD[branch.kind]();

/** A branch as a screen reader names its group. */
export function branchName(branch: { kind: BranchKind; only: boolean; count: number }) {
  const label = branchLabel(branch);
  return branch.count === 1
    ? m.map_branch_name_one({ label })
    : m.map_branch_name({ label, count: branch.count });
}

const ENGINE: Partial<Record<SearchEngine, string>> = {
  google: "Google",
  duckduckgo: "DuckDuckGo",
  bing: "Bing",
  brave: "Brave",
};
export const engineName = (engine: SearchEngine | null) =>
  (engine && ENGINE[engine]) || m.map_engine_fallback();

export const glanceOf = (destination: Destination): Glance | null =>
  typeof destination.glance === "object" && !("failed" in destination.glance)
    ? destination.glance
    : null;

/** The newest date a page gives for itself, published or updated: one, never two. */
export function newestDate(glance: Glance | null): string | null {
  let newest = glance?.published ?? null;
  for (const fact of glance?.facts ?? [])
    if (fact.kind === "date" && fact.which !== "starts" && (!newest || fact.date > newest))
      newest = fact.date;
  return newest;
}

/** What a page says of itself in its own words; nothing when the reading kept none. */
export function glanceText(destination: Destination): string | null {
  const glance = glanceOf(destination);
  if (glance) return glance.text?.trim() || null;
  return destination.snippet?.trim() || null;
}

const same = (a: string, b: string) =>
  a.toLowerCase().replace(/\W+/gu, "") === b.toLowerCase().replace(/\W+/gu, "");

/**
 * What a card says under its title: the page's own first words once read,
 * else the engine's words for it; while it is read, or when it could not be,
 * a quiet line that says so.
 */
export function cardText(destination: Destination): { text: string | null; quiet: boolean } {
  const snippet = destination.snippet?.trim() || null;
  const own = glanceOf(destination)?.text?.trim() || null;
  const text = own ?? snippet;
  if (text && !same(text, destination.title)) return { text, quiet: false };
  if (destination.glance === "reading") return { text: m.map_reading_page(), quiet: true };
  // A page that could not be read here still opens as usual: its title says enough.
  return { text: null, quiet: false };
}

export const kindOf = (destination: Destination): MapKind =>
  glanceOf(destination)?.kind ?? destination.kind;

/** What a node is called to a screen reader: its title, site and kind, and whether it was opened. */
export function nodeName(destination: Destination): string {
  const words = {
    title: destination.title,
    site: destination.site,
    kind: KIND_WORD[kindOf(destination)](),
  };
  if (destination.opened?.tab) return m.map_node_open(words);
  return destination.opened ? m.map_node_opened(words) : m.map_node_name(words);
}

const locale = () => {
  try {
    return getLocale();
  } catch {
    return undefined;
  }
};

function price(amount: string, currency: string): string {
  try {
    const value = Number(amount);
    return new Intl.NumberFormat(locale(), {
      style: "currency",
      currency,
      maximumFractionDigits: Number.isInteger(value) ? 0 : 2,
    }).format(value);
  } catch {
    return `${amount} ${currency}`;
  }
}

const rating = (tenths: number) =>
  new Intl.NumberFormat(locale(), { minimumFractionDigits: 1, maximumFractionDigits: 1 }).format(
    tenths / 10,
  );

export function duration(seconds: number): string {
  const h = Math.floor(seconds / 3600);
  const min = Math.floor((seconds % 3600) / 60);
  const s = seconds % 60;
  const two = (value: number) => String(value).padStart(2, "0");
  return h ? `${h}:${two(min)}:${two(s)}` : `${min}:${two(s)}`;
}

/** A day as the person reads one: "3 Nov 2026". */
export function day(date: string): string {
  const [year, month, dayOf] = date.split("-").map(Number);
  try {
    return new Intl.DateTimeFormat(locale(), {
      day: "numeric",
      month: "short",
      year: "numeric",
      timeZone: "UTC",
    }).format(new Date(Date.UTC(year!, month! - 1, dayOf!)));
  } catch {
    return date;
  }
}

/** The one fact a node has room for: price, else rating, else duration, else date. */
export function nodeFact(destination: Destination): string | null {
  const facts = glanceOf(destination)?.facts ?? [];
  const first = <K extends Fact["kind"]>(kind: K) =>
    facts.find((one): one is Extract<Fact, { kind: K }> => one.kind === kind);
  const cost = first("price");
  if (cost) return price(cost.amount, cost.currency);
  const range = first("price_range");
  if (range) return `${price(range.low, range.currency)}–${price(range.high, range.currency)}`;
  const stars = first("rating");
  if (stars) return `★ ${rating(stars.tenths)}`;
  const length = first("duration");
  if (length) return duration(length.seconds);
  const dated = first("date");
  if (dated) return day(dated.date);
  const published = glanceOf(destination)?.published;
  return published ? day(published) : null;
}

/** A fact as the card lists it: its label and its value. */
export function factRow(fact: Fact): { label: string; value: string } {
  switch (fact.kind) {
    case "price":
      return { label: m.map_fact_price(), value: price(fact.amount, fact.currency) };
    case "price_range":
      return {
        label: m.map_fact_price(),
        value: `${price(fact.low, fact.currency)}–${price(fact.high, fact.currency)}`,
      };
    case "rating": {
      const value = rating(fact.tenths);
      return {
        label: m.map_fact_rating(),
        value:
          fact.count === null
            ? value
            : fact.count === 1
              ? m.map_reviews_one({ rating: value })
              : m.map_reviews({
                  rating: value,
                  count: new Intl.NumberFormat(locale()).format(fact.count),
                }),
      };
    }
    case "duration":
      return { label: m.map_fact_duration(), value: duration(fact.seconds) };
    case "date":
      return {
        label:
          fact.which === "starts"
            ? m.map_fact_starts()
            : fact.which === "updated"
              ? m.map_fact_updated()
              : m.map_fact_published(),
        value: day(fact.date),
      };
    case "location":
      return { label: m.map_fact_location(), value: fact.text };
    case "author":
      return { label: m.map_fact_author(), value: fact.text };
    case "version":
      return { label: m.map_fact_version(), value: fact.text };
    case "in_stock":
      return { label: m.map_fact_in_stock(), value: fact.value ? m.map_yes() : m.map_no() };
  }
}

/** What the root says when its map could not be drawn, in plain words. */
export function failureText(search: MapSearch): string {
  if (search.spread)
    return search.failure === "no_results" || search.failure === "missing"
      ? m.map_spread_none()
      : m.map_spread_unreadable();
  const engine = engineName(search.engine);
  switch (search.failure) {
    case "challenge":
      return m.map_challenge({ engine });
    case "consent":
      return m.map_consent({ engine });
    case "login_required":
      return m.map_login_required({ engine });
    case "rate_limited":
      return m.map_rate_limited({ engine });
    case "denied":
      return m.map_access_denied({ engine });
    case "no_results":
      return m.map_no_results({ engine });
    case "offline":
      return m.map_offline();
    case "missing":
    case "unreadable":
      return m.map_nothing();
    default:
      return m.map_no_answer({ engine });
  }
}

/** The one way on from a map that could not be drawn. */
export function failureAction(search: MapSearch): "results" | "retry" | "engine" {
  switch (search.failure) {
    case "challenge":
    case "consent":
    case "login_required":
    case "denied":
    case "missing":
    case "unreadable":
      return "results";
    case "no_results":
      return "engine";
    default:
      return "retry";
  }
}
