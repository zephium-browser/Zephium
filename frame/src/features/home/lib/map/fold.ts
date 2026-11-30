const MAX_TOUCHES = 256;
const touches = new Map<string, number>();

/** Recent touches survive closing and reopening a desk. */
export const touchedAt = (search: string) => touches.get(search);
export function touch(search: string, at = Date.now()) {
  touches.delete(search);
  touches.set(search, at);
  if (touches.size > MAX_TOUCHES) touches.delete(touches.keys().next().value!);
}

/** A map left alone this long folds when its desk is opened again. */
export const FOLD_AFTER_MS = 30 * 60_000;

export type FoldFacts = {
  /** Already folded: it stays so until the person unfolds it. */
  folded: boolean;
  /** When the person last touched it, or it arrived. */
  touched: number;
  /** When the newest later search on the same desk started, if any. */
  newer: number | null;
  /** When the desk was opened. */
  opened: number;
  /** The pointer is on it, its card or quick look is open, or a page opened from it is in front. */
  held: boolean;
};

/**
 * Whether a map stands folded as a chip: once a newer search starts on its
 * desk, or the desk opens again long after it was last touched; never while it
 * is in the person's hand.
 */
export function folds(facts: FoldFacts): boolean {
  if (facts.folded) return true;
  if (facts.held) return false;
  if (facts.newer !== null && facts.newer > facts.touched) return true;
  return facts.opened - facts.touched > FOLD_AFTER_MS;
}
