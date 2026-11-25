import type { Snippet } from "svelte";
import type { Rect } from "./lanes";

export type CanvasSearchGroup = {
  id: string;
  label: string;
  box: Rect;
  head: Rect;
  draggable: boolean;
  draw: Snippet<[id: string]>;
  place: (x: number, y: number) => Promise<boolean>;
  tidy: () => Promise<boolean>;
};
