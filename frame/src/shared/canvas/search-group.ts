import type { Snippet } from "svelte";
import type { Rect } from "./lanes";

export type CanvasSearchGroup = {
  id: string;
  label: string;
  settled?: boolean;
  startedAt?: number;
  results?: number;
  box: Rect;
  head: Rect;
  stops: readonly string[];
  draggable: boolean;
  draw: Snippet<[id: string]>;
  place: (x: number, y: number) => Promise<boolean>;
  tidy: () => Promise<boolean>;
};
