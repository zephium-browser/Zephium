/** An effect root, so a test can build a runes class outside a component. */
export const effectRoot = (run: () => void): (() => void) => $effect.root(run);
