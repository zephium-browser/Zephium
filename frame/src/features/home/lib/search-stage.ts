import type { DeskPlacements, SearchMark } from "$domain/desks";
import type { HomeModel, Place } from "$domain/home";
import type { HomeIntent } from "./intent";
import type { MapHost } from "./map/host.svelte";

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
};
