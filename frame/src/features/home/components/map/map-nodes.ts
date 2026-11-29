import MapChip from "./MapChip.svelte";
import MapRoot from "./MapRoot.svelte";

/** A map search's nodes, fetched the first time a map is on the desk. */
export const mapNodes = { map: MapRoot, chip: MapChip };
