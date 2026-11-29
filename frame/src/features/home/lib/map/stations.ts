import type { MapKind, MapSearch } from "$domain/home";
import type { MapBirth } from "./layout";
import { EDGE_ROOM, FIRST_RING, MAP, PITCH, ROWS } from "./size";

type StationKind = "general" | "video" | "discussion";
export type Station = { kind: StationKind; caption: boolean; members: string[] };

const gathered = (kind: MapKind): StationKind =>
  kind === "video" ? "video" : kind === "discussion" ? "discussion" : "general";

/**
 * How many rows each station holds, chosen once for the room the map arrives
 * in: enough stations to fit across, never fewer than three rows or more than five.
 */
export function rowsFor(width: number, count: number, lead: boolean, more: boolean): number {
  const room = width - MAP.root.width - (lead ? PITCH.lead + PITCH.sub : 0) - EDGE_ROOM;
  const fit = Math.max(1, Math.floor(room / PITCH.node));
  const least = more ? ROWS.min : Math.max(1, Math.min(ROWS.min, count));
  return Math.min(ROWS.max, Math.max(least, Math.ceil(count / fit)));
}

/** The rows each map was born with: chosen once, when its destinations first arrive, then kept. */
export class Births {
  private readonly held = new Map<string, MapBirth>();

  of(search: MapSearch, width: number): MapBirth {
    const held = this.held.get(search.id);
    if (held) return held;
    if (!search.destinations.length)
      return { rows: search.state === "reading" ? rowsFor(width, FIRST_RING, false, true) : 0 };
    const birth = {
      rows: rowsFor(
        width,
        search.destinations.length - (search.lead ? 1 : 0),
        search.lead !== null,
        search.more || search.state === "arriving",
      ),
    };
    this.held.set(search.id, birth);
    return birth;
  }
}

/**
 * Destinations in relevance order filled into stations top to bottom, then
 * left to right. Videos and discussions gather into stations of their own,
 * opened where their best one fell. Stations only ever join the end, so each
 * is fixed by the destinations ranked before it: appending never moves one drawn.
 */
export function stations(
  destinations: readonly { id: string; kind: MapKind }[],
  rows: number,
): Station[] {
  const all: Station[] = [];
  const open = new Map<StationKind, Station>();
  for (const one of destinations) {
    const kind = gathered(one.kind);
    let station = open.get(kind);
    if (!station || station.members.length >= rows) {
      const first = !all.some((held) => held.kind === kind);
      station = { kind, caption: kind !== "general" && first, members: [] };
      all.push(station);
      open.set(kind, station);
    }
    station.members.push(one.id);
  }
  return all;
}
