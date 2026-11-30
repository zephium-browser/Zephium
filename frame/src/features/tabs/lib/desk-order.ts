/** Keeps the order desks were last shown in: gone ones leave, new ones come in at the top. */
export function stableOrder(previous: readonly string[], ids: readonly string[]): string[] {
  if (previous.length === 0) return [...ids];
  const present = new Set(ids);
  const known = new Set(previous);
  const kept = previous.filter((id) => present.has(id));
  const fresh = ids.filter((id) => !known.has(id));
  const next = [...fresh, ...kept];
  return next.length === previous.length && next.every((id, at) => id === previous[at])
    ? (previous as string[])
    : next;
}
