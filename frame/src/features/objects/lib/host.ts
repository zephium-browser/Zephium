import type { Snippet } from "svelte";
import type { PickFrom } from "./types";

/** Asks native once for the icon of an origin no tab has shown: `(origin) => void`. */
export const objectProbe = Symbol("object-probe");
/** Drawn under a checkable plan or list where its host offers more: `Snippet<[id]>`. */
export const objectFoot = Symbol("object-foot");
/** A pick's page drawn over it where its host shows where things came from: `Snippet<[PickFrom]>`. */
export const objectPage = Symbol("object-page");

export type ObjectFoot = Snippet<[string]>;
export type ObjectPage = Snippet<[PickFrom]>;
