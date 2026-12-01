/** At most this many things are selected at once; the oldest goes first. */
export const MAX_SELECTED = 24;

/**
 * What is selected after a click on `id`: it alone, or, with a key held, it
 * added to what is selected or taken out of it.
 */
export function choose(selected: readonly string[], id: string, add: boolean): string[] {
  if (!add) return selected.length === 1 && selected[0] === id ? [...selected] : [id];
  if (selected.includes(id)) return selected.filter((one) => one !== id);
  return [...selected, id].slice(-MAX_SELECTED);
}

/** What stays selected once the desk no longer draws some of it. */
export const held = (selected: readonly string[], drawn: ReadonlySet<string>) =>
  selected.filter((id) => drawn.has(id));
