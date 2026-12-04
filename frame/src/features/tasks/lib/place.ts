import type { TaskScope } from "$domain/tasks";

/** Where the tool is looking. Search is not a place: typing searches from wherever it is. */
export type Place =
  | { kind: "inbox" }
  | { kind: "today" }
  | { kind: "upcoming" }
  | { kind: "agents" }
  | { kind: "area"; area: string }
  | { kind: "project"; project: string }
  | { kind: "done" }
  | { kind: "trash" };

/** Days Upcoming reads by day: four weeks, which the week strip pages through. */
export const UPCOMING_DAYS = 28;
const ID = /^[A-Za-z0-9_-]{1,29}$/u;

/** The place a kept tool state names; anything unreadable is Today. Kept short: the
 *  tool's saved filter holds 32 characters. */
export function readPlace(saved: string): Place {
  if (
    saved === "inbox" ||
    saved === "upcoming" ||
    saved === "agents" ||
    saved === "done" ||
    saved === "trash"
  )
    return { kind: saved };
  const [prefix, id] = [saved.slice(0, 2), saved.slice(2)];
  if (prefix === "a:" && ID.test(id)) return { kind: "area", area: id };
  if (prefix === "p:" && ID.test(id)) return { kind: "project", project: id };
  return { kind: "today" };
}

export function writePlace(place: Place): string {
  if (place.kind === "area") return `a:${place.area}`;
  if (place.kind === "project") return `p:${place.project}`;
  return place.kind;
}

export const samePlace = (a: Place, b: Place) => writePlace(a) === writePlace(b);

/** What Rust is asked for. A search covers every area; its results come grouped by area. */
export function scopeOf(place: Place, search: string): TaskScope {
  const text = search.trim();
  if (text) return { view: "search", search: text };
  switch (place.kind) {
    case "inbox":
      return { view: "inbox" };
    case "today":
      return { view: "today" };
    case "upcoming":
      return { view: { upcoming: { days: UPCOMING_DAYS } } };
    case "agents":
      return { view: "agent_work" };
    case "area":
      return { view: "area", area: place.area };
    case "project":
      return { view: "project", project: place.project };
    case "done":
      return { view: "done" };
    case "trash":
      return { view: "trash" };
  }
}
