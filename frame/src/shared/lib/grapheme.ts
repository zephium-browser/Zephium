let segmenter: Intl.Segmenter | undefined;

/**
 * At most `max` code units of `text`, cut only between whole characters: a
 * joined emoji, a flag and a letter with its accent are each one, so a cut
 * never leaves half of one behind.
 */
export function clipGraphemes(text: string, max: number): string {
  if (text.length <= max) return text;
  segmenter ??= new Intl.Segmenter(undefined, { granularity: "grapheme" });
  let cut = "";
  for (const { segment } of segmenter.segment(text)) {
    if (cut.length + segment.length > max) break;
    cut += segment;
  }
  return cut;
}
