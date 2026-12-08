import type { MapSearch } from "$domain/home";

/** The engine answered with a page only the person can get past: its consent or its check. */
export const needsPerson = (search: MapSearch) =>
  search.state === "failed" && (search.failure === "consent" || search.failure === "challenge");

/** The key that shows a map's rest. */
export const restKey = (search: string) => `${search}/*rest`;

/**
 * How the search stands: its results page's picture over its words, its first
 * results in that same place while it has no picture (and while they are on
 * their way, so it never moves as they arrive), or a plate of its words once
 * it found nothing. Never an engine's or a site's mark in a picture's place.
 */
export type RootFace = "picture" | "results" | "plate";

export function rootFace(search: MapSearch): RootFace {
  if (search.state === "failed" || search.spread) return "plate";
  if (search.results.picture) return "picture";
  return search.destinations.length || search.state !== "settled" ? "results" : "plate";
}
