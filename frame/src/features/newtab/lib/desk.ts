import type { Snippet } from "svelte";
import type { Rect, Viewport } from "$shared/canvas";

/** What the desk hands what is drawn on it: the bands it must keep clear, and where to say where it is seen from. */
export type DeskStage = {
  top: number;
  enterAgent: () => void;
  foot: number;
  /** Where the trail starts under the day's words, from the desk's top. */
  rest: number | null;
  onviewport: (view: Readonly<Viewport>) => void;
  onwork: (work: Readonly<Rect> | null) => void;
  /** What is drawn on the desk hands up its tools, stood in a notch of the window's foot; null takes them away. */
  tools: (tools: Snippet<[(width: number, rtl: boolean) => void]> | null) => void;
};

/** The canvas's camera and where its work stands, once there is both: the ground is drawn under it. */
export type DeskCamera = { view: Viewport; work: Rect };
