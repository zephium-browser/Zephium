import type {
  MapAlso,
  MapChange_Serialize,
  MapDestination,
  MapFailure,
  MapGlance,
  MapNetwork,
  MapOfficial,
  MapOutcome,
  MapPlace_Serialize,
  MapRow_Serialize,
} from "$shared/ipc/bindings";
import { MAX_DESTINATIONS } from "./model";

/** A map's place in one slot: read so far, or failed. */
type PlaceState =
  | { kind: "place"; place: MapPlace_Serialize; complete: boolean }
  | { kind: "failed"; failure: MapFailure };

/** What a map's changes have said so far, latest of each kind. */
export type MapState = {
  seq: number;
  live: boolean;
  /** Only what a folded map shows: native sends it whole again when it opens. */
  light: boolean;
  first: {
    official: MapOfficial | null;
    social: MapNetwork[];
    organic: number;
    also: MapAlso[];
  } | null;
  places: readonly [PlaceState | null, PlaceState | null];
  compare: MapRow_Serialize[] | null;
  end: MapOutcome | null;
  /** Why an inside read was refused, by `slot/entry`. */
  refused: ReadonlyMap<string, MapFailure>;
  /** The map's destinations in the order they were first named; null before the results are read. */
  destinations: readonly MapDestination[] | null;
  more: boolean;
  glances: ReadonlyMap<string, MapGlance>;
  glanceFailed: ReadonlyMap<string, MapFailure>;
};

export const EMPTY_MAP: MapState = {
  seq: -1,
  live: true,
  light: false,
  first: null,
  places: [null, null],
  compare: null,
  end: null,
  refused: new Map(),
  destinations: null,
  more: false,
  glances: new Map(),
  glanceFailed: new Map(),
};

/** A later list keeps every place already given: what was named stays where it is; what is new joins the end. */
function merge(
  held: readonly MapDestination[] | null,
  next: readonly MapDestination[],
): MapDestination[] {
  const fresh = new Map(next.map((one) => [one.id, one]));
  const kept = (held ?? []).map((one) => fresh.get(one.id) ?? one);
  const known = new Set(kept.map((one) => one.id));
  const added = next.filter((one) => !known.has(one.id) && known.add(one.id));
  return [...kept, ...added].slice(0, MAX_DESTINATIONS);
}

const named = (map: MapState, id: string) => !!map.destinations?.some((one) => one.id === id);

const slotOf = (slot: number) => (slot === 0 || slot === 1 ? slot : null);

/**
 * One change folded into a map. A change at or below what is held is already
 * in it and leaves the map as it was; so does one naming a slot a map does not have.
 */
export function fold(map: MapState, change: MapChange_Serialize): MapState {
  if (!Number.isSafeInteger(change.seq) || change.seq <= map.seq) return map;
  const next = { ...map, seq: change.seq };
  switch (change.type) {
    case "first_layer":
      return {
        ...next,
        first: {
          official: change.official,
          social: change.social,
          organic: change.organic,
          also: change.also,
        },
      };
    case "place":
    case "place_failed": {
      const slot = slotOf(change.slot);
      if (slot === null) return next;
      const places: [PlaceState | null, PlaceState | null] = [...map.places];
      places[slot] =
        change.type === "place"
          ? { kind: "place", place: change.place, complete: change.complete }
          : { kind: "failed", failure: change.failure };
      return { ...next, places };
    }
    case "compare":
      return { ...next, compare: change.rows };
    case "end":
      return { ...next, end: change.outcome };
    case "opened": {
      if (change.result.kind !== "refused") return next;
      const refused = new Map(map.refused);
      refused.set(`${change.slot}/${change.id}`, change.result.failure);
      return { ...next, refused };
    }
    case "destinations":
      return {
        ...next,
        destinations: merge(map.destinations, change.destinations),
        more: change.more,
      };
    case "glance": {
      if (!named(map, change.id)) return next;
      const glances = new Map(map.glances);
      glances.set(change.id, change.glance);
      const glanceFailed = new Map(map.glanceFailed);
      glanceFailed.delete(change.id);
      return { ...next, glances, glanceFailed };
    }
    case "glance_failed": {
      if (!named(map, change.id) || map.glances.has(change.id)) return next;
      const glanceFailed = new Map(map.glanceFailed);
      glanceFailed.set(change.id, change.failure);
      return { ...next, glanceFailed };
    }
    default:
      return next;
  }
}

/** A snapshot's map: its changes replayed in order, held at the seq it names. */
export function replay(
  changes: readonly MapChange_Serialize[],
  live: boolean,
  light = false,
): MapState {
  let map: MapState = { ...EMPTY_MAP, live, light };
  for (const change of changes) map = fold(map, change);
  return map;
}
