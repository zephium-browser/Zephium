const lowercase = (value: string) => value.toLowerCase().replaceAll("i\u0307", "i");
let titleSegments: Intl.Segmenter | undefined;

/** The span of `title` the query accounts for, or null when it matches nowhere. */
export function matchRange(
  title: string,
  query: string,
  fold: (value: string) => string = lowercase,
): [number, number] | null {
  const needle = fold(query.trim());
  if (!needle) return null;
  const folded = fold(title);
  const at = folded.indexOf(needle);
  if (at < 0) return null;
  const end = at + needle.length;

  // Offsets in the folded string are not always offsets in the title:
  // lowercasing can expand one character (İ → i + combining dot), and a
  // query can name part of one drawn character (an accent's letter, a flag's
  // rainbow) however the lengths happen to line up. The title's own
  // characters are what a span may mark, so every offset is mapped through
  // them and a partial match takes the whole character it falls in.
  titleSegments ??= new Intl.Segmenter(undefined, { granularity: "grapheme" });
  let offset = 0;
  let start: number | undefined;
  for (const { segment, index } of titleSegments.segment(title)) {
    const next = offset + fold(segment).length;
    if (start === undefined && next > at) start = index;
    if (next >= end) return [start ?? index, index + segment.length];
    offset = next;
  }
  return null;
}
