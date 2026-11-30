/** A run of a line a reader marked as a token: where it starts and ends, and what it is. */
export type TokenSpan<K extends string = string> = {
  start_utf16: number;
  end_utf16: number;
  kind: K;
};

/** A run of the line as typed: plain words, or what the reader took a token as. */
export type Segment<K extends string = string> = {
  text: string;
  kind: K | null;
  start: number;
  end: number;
};

/** The spans over the line, in order, inside it and never overlapping. A reading for
 *  other words, or a malformed one, draws nothing rather than the wrong thing. */
export function cleanSpans<S extends TokenSpan>(text: string, spans: readonly S[]): S[] {
  const kept: S[] = [];
  let reached = 0;
  for (const span of [...spans].sort((a, b) => a.start_utf16 - b.start_utf16)) {
    const { start_utf16: start, end_utf16: end } = span;
    if (!Number.isInteger(start) || !Number.isInteger(end)) continue;
    if (start < reached || end <= start || end > text.length) continue;
    kept.push(span);
    reached = end;
  }
  return kept;
}

/** Spans read from `from` still true of `text`: all of them while the words are the
 *  same, else only those inside what the two still share from the start. */
export function liveSpans<S extends TokenSpan>(
  text: string,
  from: string,
  spans: readonly S[],
): S[] {
  const clean = cleanSpans(text, spans);
  if (from === text) return clean;
  let kept = 0;
  while (kept < from.length && kept < text.length && from[kept] === text[kept]) kept++;
  return clean.filter((span) => span.end_utf16 <= kept);
}

/** The line cut where the reader found tokens, so a layer can draw them under the words. */
export function segments<K extends string>(
  text: string,
  spans: readonly TokenSpan<K>[],
): Segment<K>[] {
  const out: Segment<K>[] = [];
  let at = 0;
  for (const span of cleanSpans(text, spans)) {
    if (span.start_utf16 > at)
      out.push({
        text: text.slice(at, span.start_utf16),
        kind: null,
        start: at,
        end: span.start_utf16,
      });
    out.push({
      text: text.slice(span.start_utf16, span.end_utf16),
      kind: span.kind,
      start: span.start_utf16,
      end: span.end_utf16,
    });
    at = span.end_utf16;
  }
  if (at < text.length) out.push({ text: text.slice(at), kind: null, start: at, end: text.length });
  return out;
}
