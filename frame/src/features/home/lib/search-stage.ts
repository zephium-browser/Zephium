import type { DeskPlacements, SearchMark } from "$domain/desks";
import type { HomeModel, LedgerEntry, Place, ThreadView } from "$domain/home";
import type { HomeIntent } from "./intent";
import type { MapHost } from "./map/host.svelte";
import type { EngineWell } from "./map/well.svelte";

export type HomeSearchStage = {
  home: HomeModel;
  placements: DeskPlacements | null;
  open: readonly string[];
  /** What the desk's maps share with the layer over them. */
  map: MapHost | null;
  lead: string | null;
  centre: { search: string; serial: number } | null;
  marked: { search: string; entry: string } | null;
  onopen: (search: string) => void;
  onintent: (intent: HomeIntent) => void;
  mark: (place: Place) => ImageData | null;
  saved: (search: string) => SearchMark | null;
  /** The desk's threads, oldest first, and the one drawn open. */
  threads: readonly ThreadView[];
  current: string | null;
  /** Every thread stands as its card; the camera takes them all in. */
  overview: boolean;
  /** Counted each time the whole desk should be framed. */
  fit: number;
  onoverview: (overview: boolean) => void;
  /** Goes to the moment before or after the one in front, along the spine. */
  onstep: (step: -1 | 1) => void;
  ledger: (moment: string) => Promise<readonly LedgerEntry[] | null>;
  /** Lays an engine's own page inside its moment while the engine asks the person to choose. */
  well?: EngineWell | null;
};
