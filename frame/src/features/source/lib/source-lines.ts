/** Lines drawn at most. A page's source can run to millions of lines once
 *  minified code is unfolded; past this the rest stays in the copy. */
export const MAX_LINES = 20_000;
/** Lines per block, so the browser can skip the blocks off screen. */
export const CHUNK = 200;

export type SourceLines = {
  /** The lines drawn, in blocks. */
  chunks: { start: number; lines: string[] }[];
  /** Every line the source has. */
  total: number;
  /** Fewer lines are drawn than the source has. */
  cut: boolean;
};

/** Splits source text on any line ending and groups what is drawn. */
export function sourceLines(text: string): SourceLines {
  // A final line ending closes the last line; it does not start an empty one.
  const body = text.replace(/(?:\r\n|\r|\n)$/u, "");
  const shown = body.split(/\r\n?|\n/u, MAX_LINES);
  let total = shown.length;
  if (total === MAX_LINES) {
    // Count line breaks without allocating a string for every hidden line.
    total = 1;
    for (let i = 0; i < body.length; i++) {
      if (body[i] === "\n" || (body[i] === "\r" && body[i + 1] !== "\n")) total++;
    }
  }
  const chunks: SourceLines["chunks"] = [];
  for (let start = 0; start < shown.length; start += CHUNK) {
    chunks.push({ start, lines: shown.slice(start, start + CHUNK) });
  }
  return { chunks, total, cut: shown.length < total };
}
