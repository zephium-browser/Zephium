import type { Snippet } from "svelte";
import type { Rect } from "./lanes";

export type CanvasSearchGroup = {
  id: string;
  label: string;
  box: Rect;
  head: Rect;
  /**
   * A map, framed as it arrives: born once its destinations are named or it
   * failed. `content` is what is drawn of it, in canvas space, inside the room it keeps.
   */
  map?: { born: boolean; content?: Rect };
  /** Part of the moment in front, or its card on the spine: what the camera frames at rest. */
  focus?: "moment" | "card";
  stops: readonly string[];
  draggable: boolean;
  /** Lines may end on it, so the flow gives it ends to draw them to. */
  ends?: boolean;
  draw: Snippet<[id: string]>;
  place: (x: number, y: number) => Promise<boolean>;
  tidy: () => Promise<boolean>;
};

/** A desk's agent work, as its searches must stand clear of it. */
export type DeskWork = {
  /** What the agents' runs and the person's own things take on the canvas. */
  boxes: readonly Rect[];
  /** How many requests stand on the desk. */
  requests: number;
  /** When the newest was asked, in ms since the epoch. */
  at: number | null;
};
