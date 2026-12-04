import type { Destination, MapSearch } from "$domain/home";

/** A subpage as the map draws it: one of the destination's own, or a section of the lead's read place. */
export type SubItem = {
  id: string;
  label: string;
  host: string | null;
  target: { kind: "sub"; id: string; sub: string } | { kind: "row"; row: string };
  /** Its page while it is open, or "" once it was opened and closed; null if never opened. */
  tab: string | null | "";
};

/** The element a destination's card and quick look grow from. */
export const cardId = (search: string, id: string) => `map:${search}/${id}`;

const plain = (text: string) => text.toLowerCase().replace(/[^\p{L}\p{N}]+/gu, "");

/**
 * A destination's subpages as the map lists them: the lead's read sections
 * once its place is held. A section that only repeats the page's own title
 * or its site's name says nothing and is left out.
 */
export function subsOf(search: MapSearch, destination: Destination): SubItem[] {
  const own = new Set([destination.title, destination.site, destination.host].map(plain));
  return listedSubs(search, destination).filter((sub) => !own.has(plain(sub.label)));
}

function listedSubs(search: MapSearch, destination: Destination): SubItem[] {
  if (destination.id === search.lead && search.place?.rows.length)
    return search.place.rows.map((row) => ({
      id: `r-${row.id}`,
      label: row.label,
      host: row.host,
      target: { kind: "row", row: row.id },
      tab: tabOf(search, row.id, null),
    }));
  return destination.subpages.map((sub) => ({
    id: sub.id,
    label: sub.label,
    host: null,
    target: { kind: "sub", id: destination.id, sub: sub.id },
    tab: destination.subs.has(sub.id) ? (destination.subs.get(sub.id) ?? "") : null,
  }));
}

function tabOf(search: MapSearch, row: string, fallback: string | null): string | null | "" {
  const page = search.pages.find((one) => one.from?.kind === "row" && one.from.row === row);
  return page ? (page.tab ?? "") : fallback;
}
