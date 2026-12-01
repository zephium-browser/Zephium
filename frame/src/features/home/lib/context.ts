import type { Component } from "svelte";
import type { IconRef } from "$shared/ipc/bindings";
import type { LedgerEntry, Place } from "$domain/home";
import type { DeskElement, SearchMark } from "$domain/desks";
import type { NoteSession } from "$domain/notes";
import type { OwnedObjects } from "$domain/resources";
import type { HomeIntent } from "./intent";
import type { MapHost } from "./map/host.svelte";
import type { EngineWell } from "./map/well.svelte";

/** Draws what a thing the person put on the desk holds, by what owns its kind. */
export type ElementView = () => Promise<{
  default: Component<{
    element: DeskElement;
    owned: OwnedObjects | null;
    notes: NoteSession | null;
    fresh?: boolean;
  }>;
}>;

/** Where the things the person puts on the desk are read from and written to. */
export type ElementSources = {
  view: ElementView;
  owned: OwnedObjects | null;
  notes: NoteSession | null;
  /** The resource just put down, to be typed into. */
  fresh: string | null;
};

/** What the desk's nodes share with the canvas that draws them. */
export const homeTop = Symbol("home-top");

export type HomeTop = {
  intent(intent: HomeIntent): void;
  /** What Enter or a double click does on a stop. */
  activate(stop: string): void;
  /** Shows what a section holds, or hides it again. */
  fold(stop: string): void;
  /** A click: the stop alone is selected, or added to what is, or taken out of it. */
  select(stop: string, add: boolean): void;
  selected(stop: string): boolean;
  /** The pointer rests on a stop, to show what it is; null as it leaves. */
  hover(stop: string | null): void;
  /** A line leads to what is selected. */
  lit(node: string): boolean;
  /** A node that was not on the desk a moment ago. */
  arrived(id: string): boolean;
  /** The pixels of an icon native holds, if it holds them. */
  icon(ref: IconRef | null): ImageData | null;
  /** A site's icon, as the frame around the desk finds it. */
  mark(place: Place): ImageData | null;
  /** A search drawn but not yet saved, or saved and no longer readable. */
  saved(search: string): SearchMark | null;
  /** What the person put on the desk is drawn from; absent, only its head stands. */
  elements: ElementSources | null;
  /** How tall a thing put on the desk drew itself. */
  measure(element: string, height: number): void;
  /** What the desk's maps share: their card, quick look, choice and folding. */
  map?: MapHost | null;
  /** The hosts a moment contacted, all without cookies; null until native answers. */
  ledger?: (moment: string) => Promise<readonly LedgerEntry[] | null>;
  /** Lays an engine's own page inside its moment while the engine asks the person to choose. */
  well?: EngineWell | null;
};
