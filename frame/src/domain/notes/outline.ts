import { noteOpening } from "$shared/lib/note-opening";

/** A note's title and preview as the list shows them while it is being
 *  edited, before the saved file's own description comes back. It runs on
 *  every keystroke, so it reads only as many lines as a preview needs. */
const PREVIEW_CHARS = 180;

/** Remove paired emphasis runs, leaving underscores inside identifiers alone. */
function emphasis(text: string, tail: string): string {
  if (!text.includes("_")) return text;
  // Look past the preview only to finish a pair that started inside it.
  const source = text + tail;
  const open: { index: number; width: number }[] = [];
  const paired = new Set<number>();
  for (const match of source.matchAll(/_+/gu)) {
    const index = match.index;
    if (index >= text.length && !open.length) break;
    const width = match[0].length;
    const end = index + width;
    // Keep both units of an adjacent supplementary character.
    const left = source.slice(Math.max(0, index - 2), index);
    const right = source.slice(end, end + 2);
    const start = open.at(-1);
    if (start?.width === width && /\S$/u.test(left) && !/^[\p{L}\p{M}\p{N}]/u.test(right)) {
      if (start.index < text.length) {
        paired.add(start.index);
        paired.add(index);
      }
      open.pop();
    } else if (!/[\p{L}\p{M}\p{N}]$/u.test(left) && /^\S/u.test(right)) {
      open.push({ index, width });
    }
  }
  return text.replace(/_+/gu, (run, index: number) => (paired.has(index) ? "" : run));
}

function plain(line: string): string {
  // A destination may be larger than the preview (e.g. an embedded image).
  // Skip it without losing the caption that follows it on the same line.
  const limit = 4 * PREVIEW_CHARS;
  let end = 0;
  let text = "";
  while (end < line.length && text.length < limit) {
    const clipped = line.slice(end, end + limit - text.length);
    const link = /!?\[((?:\\.|[^[\]\\])*)\]\(/u.exec(clipped);
    const close = link ? line.indexOf(")", end + link.index + link[0].length) : -1;
    if (!link || close < 0) {
      text += clipped;
      end += clipped.length;
      break;
    }
    text += clipped.slice(0, link.index) + link[1]!;
    end = close + 1;
  }
  return emphasis(
    text
      .replace(
        /!?\[\[([^\]|]*)\|?([^\]]*)\]\]/gu,
        (_all, target: string, alias: string) => alias || target,
      )
      .replace(/^\s{0,3}(?:[-+*]|\d{1,9}[.)])\s+(?:\[[ xX]\]\s+)?/u, "")
      .replace(/^\s{0,3}>\s?/u, ""),
    line.slice(end),
  )
    .replace(/[*~`]+/gu, "")
    .replace(/\\(.)/gu, "$1")
    .trim();
}

function* lines(text: string, from: number): Generator<string> {
  let start = from;
  while (start <= text.length) {
    const end = text.indexOf("\n", start);
    yield text.slice(start, end === -1 ? text.length : end);
    if (end === -1) return;
    start = end + 1;
  }
}

export function outline(markdown: string): { heading: string | null; preview: string } {
  const { title, body } = noteOpening(markdown);
  const heading = title ? plain(title) || null : null;
  let preview = "";
  for (const line of lines(markdown, body)) {
    if (/^\s*(?:```|~~~|---\s*$)/u.test(line)) continue;
    const text = plain(line.replace(/^\s{0,3}#{1,6}\s+/u, ""));
    if (text) preview += (preview ? " " : "") + text;
    if (preview.length > PREVIEW_CHARS) break;
  }
  const chars = [...preview];
  return {
    heading,
    preview:
      chars.length > PREVIEW_CHARS
        ? `${chars.slice(0, PREVIEW_CHARS).join("").trimEnd()}…`
        : preview,
  };
}

/** Whether a note holds nothing worth keeping. */
export function blank(markdown: string): boolean {
  return markdown.replace(/^#{1,6}\s*$/gmu, "").trim() === "";
}
