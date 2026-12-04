/** Something with an id and the id it came from. */
export type Linked = { id: string; parent: string | null };
export type Grown<T> = { item: T; children: readonly Grown<T>[] };

/** Deeper than this, a chain stops growing. */
export const MAX_DEPTH = 12;

/**
 * Items as trees in the order given: each under the one it was opened from,
 * and those whose opener is not among them as roots. A malformed chain that
 * loops is broken where it closes.
 */
export function grow<T extends Linked>(items: readonly T[]): Grown<T>[] {
  const ids = new Set(items.map((item) => item.id));
  const children = new Map<string, T[]>();
  const roots: T[] = [];
  for (const item of items) {
    if (item.parent !== null && item.parent !== item.id && ids.has(item.parent)) {
      const held = children.get(item.parent);
      if (held) held.push(item);
      else children.set(item.parent, [item]);
    } else roots.push(item);
  }
  const seen = new Set<string>();
  const build = (item: T, depth: number): Grown<T> => {
    seen.add(item.id);
    const kids = depth >= MAX_DEPTH ? [] : (children.get(item.id) ?? []);
    return {
      item,
      children: kids.filter((kid) => !seen.has(kid.id)).map((kid) => build(kid, depth + 1)),
    };
  };
  const grown = roots.map((root) => build(root, 0));
  // Items on a loop have no root to hang from: each starts its own tree.
  for (const item of items) if (!seen.has(item.id)) grown.push(build(item, 0));
  return grown;
}
