import type { DeskPlacements, SearchMark } from "$domain/desks";
import type { HomeModel, Place } from "$domain/home";
import type { HomeIntent } from "./intent";

export type HomeSearchStage = {
  home: HomeModel;
  placements: DeskPlacements | null;
  open: readonly string[];
  lead: string | null;
  centre: { search: string; serial: number; fresh?: boolean } | null;
  marked: { search: string; entry: string } | null;
  onopen: (search: string) => void;
  onintent: (intent: HomeIntent) => void;
  mark: (place: Place) => ImageData | null;
  saved: (search: string) => SearchMark | null;
};
