import type { MenuEntry } from "../Menu/Menu.svelte";

/** An overflow menu earns its place with three real actions; fewer belong in plain sight. */
const OVERFLOW_MIN = 3;

function realActions(entries: readonly MenuEntry[]): number {
  return entries.filter((entry) => entry.kind === "item" || entry.kind === "submenu").length;
}

export const overflowAllowed = (entries: readonly MenuEntry[]) =>
  realActions(entries) >= OVERFLOW_MIN;
