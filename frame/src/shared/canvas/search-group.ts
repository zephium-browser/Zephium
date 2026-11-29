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
  stops: readonly string[];
  draggable: boolean;
  draw: Snippet<[id: string]>;
  place: (x: number, y: number) => Promise<boolean>;
  tidy: () => Promise<boolean>;
};
