/** How long typed letters keep adding to one search, as a menu's type-ahead does. */
export const TYPE_AHEAD_MS = 700;

/**
 * The row a typed prefix lands on, searching on from `from`. Pressing one letter
 * again steps to the next name that starts with it; a longer prefix stays on the
 * row it already matches.
 */
export function typeAheadMatch(names: readonly string[], query: string, from: number): number {
  const wanted = query.toLocaleLowerCase();
  if (!wanted || names.length === 0) return -1;
  const repeat = [...wanted].every((char) => char === wanted[0]);
  const prefix = repeat ? wanted[0]! : wanted;
  const start = repeat || from < 0 ? from + 1 : from;
  for (let step = 0; step < names.length; step++) {
    const at = (((start + step) % names.length) + names.length) % names.length;
    if (names[at]!.toLocaleLowerCase().startsWith(prefix)) return at;
  }
  return -1;
}
