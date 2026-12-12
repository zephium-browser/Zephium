import type { SpaceLookInputV1 } from "$shared/ipc/bindings";

export { SPACE_COLORS, SPACE_SYMBOLS, emojiOf } from "$shared/lib/space-symbols";

/** A new space wears nothing: no icon, no hue, the window's own theme. */
export const FRESH_LOOK: SpaceLookInputV1 = { icon: null, color: 0, theme: null };

let markSegments: Intl.Segmenter | undefined;

/** The first character of a name as a reader sees it: a joined emoji, a flag
 *  and an accent on its letter each stay whole. */
export function firstGrapheme(text: string): string {
  markSegments ??= new Intl.Segmenter(undefined, { granularity: "grapheme" });
  for (const { segment } of markSegments.segment(text)) return segment;
  return "";
}
