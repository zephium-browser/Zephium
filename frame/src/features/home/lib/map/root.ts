import type { MapSearch } from "$domain/home";

/** The engine answered with a page only the person can get past: its consent or its check. */
export const needsPerson = (search: MapSearch) =>
  search.state === "failed" && (search.failure === "consent" || search.failure === "challenge");

/** The key that shows a map's rest. */
export const restKey = (search: string) => `${search}/*rest`;

/** Whether the search stands as its results page's picture over its words. */
export const pictured = (search: MapSearch) => search.state !== "failed" && !search.spread;
