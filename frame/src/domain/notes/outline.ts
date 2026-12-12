/** A note's title and preview as the list shows them while it is being
 *  edited, before the saved file's own description comes back. It runs on
 *  every keystroke, so it reads only as many lines as a preview needs. */
const PREVIEW_CHARS = 180;
const FRONT_MATTER = /^---\r?\n(?:[\s\S]*?\r?\n)??(?:---|\.\.\.)[ \t]*(?:\r?\n|$)/u;
const SETEXT = /^ {0,3}(?:=+|-+)[ \t]*\r?$/u;

/** Remove paired emphasis runs, leaving underscores inside identifiers alone. */
function emphasis(text: string): string {
  const parts = text.split(/(_+)/u);
  const open: number[] = [];
  for (let i = 1; i < parts.length; i += 2) {
    const left = parts[i - 1] ?? "";
    const right = parts[i + 1] ?? "";
    const start = open.at(-1);
    if (
      start !== undefined &&
      parts[start] === parts[i] &&
      /\S$/u.test(left) &&
      !/^[\p{L}\p{M}\p{N}]/u.test(right)
    ) {
      parts[start] = "";
      parts[i] = "";
      open.pop();
    } else if (!/[\p{L}\p{M}\p{N}]$/u.test(left) && /^\S/u.test(right)) open.push(i);
  }
  return parts.join("");
}

function plain(line: string): string {
  // A single enormous line needs no more than a preview's worth of cleaning.
  const limit = 4 * PREVIEW_CHARS;
  // A destination can extend beyond the preview. Keep its label even then.
  const clipped = line.slice(0, limit);
  const text = clipped.replace(/!?\[([^[\]]*)\]\([^)]*$/u, (match, label: string) =>
    line.length > limit && line.indexOf(")", limit) >= 0 ? label : match,
  );
  return emphasis(
    text
      .replace(
        /!?\[\[([^\]|]*)\|?([^\]]*)\]\]/gu,
        (_all, target: string, alias: string) => alias || target,
      )
      .replace(/!?\[([^\]]*)\]\([^)]*\)/gu, "$1")
      .replace(/^\s{0,3}(?:[-+*]|\d{1,9}[.)])\s+(?:\[[ xX]\]\s+)?/u, "")
      .replace(/^\s{0,3}>\s?/u, ""),
  )
    .replace(/[*~`]+/gu, "")
    .replace(/\\(.)/gu, "$1")
    .trim();
}

/** Whether a line reads as paragraph text. A `===` or `---` under it then
 *  underlines a heading; under a list, quote, fence, rule, definition or HTML
 *  block it does not. */
function paragraph(line: string): boolean {
  if (!/^ {0,3}\S/u.test(line)) return false;
  if (/^\s{0,3}(?:[-*_][ \t]*){3,}\s*$/u.test(line)) return false;
  return !/^\s{0,3}(?:[-+*](?:\s|$)|\d{1,9}[.)](?:\s|$)|>|`{3,}|~{3,}|#{1,6}(?:\s|$)|\[[^\]]*\]:|<[!?]|<\/?(?:address|article|aside|blockquote|body|div|footer|form|h[1-6]|head|header|hr|html|li|main|nav|ol|p|pre|script|section|style|table|ul)(?=[\s/>])|<\/?[a-zA-Z][\w-]*\s*\/?>\s*$)/u.test(
    line,
  );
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
  const front =
    markdown.startsWith("---\n") || markdown.startsWith("---\r\n")
      ? FRONT_MATTER.exec(markdown)
      : null;
  let heading: string | null = null;
  let seen = false;
  // The first non-blank line waits for the next one, which may underline it.
  let held: string | null = null;
  let preview = "";
  let full = false;
  const keep = (line: string): void => {
    if (/^\s*(?:```|~~~|---\s*$)/u.test(line)) return;
    // A single enormous line needs no more than a preview's worth of cleaning.
    const text = plain(line.replace(/^\s{0,3}#{1,6}\s+/u, ""));
    if (text) preview += (preview ? " " : "") + text;
    full = preview.length > PREVIEW_CHARS;
  };
  for (const line of lines(markdown, front ? front[0].length : 0)) {
    if (!seen) {
      if (line.trim() === "") continue;
      seen = true;
      const title = /^\s{0,3}#{1,6}\s+(.*?)\s*#*\s*$/u.exec(line);
      if (title) {
        heading = plain(title[1]!) || null;
        continue;
      }
      held = line;
      continue;
    }
    if (held !== null) {
      const first = held;
      held = null;
      if (paragraph(first) && SETEXT.test(line)) {
        heading = plain(first) || null;
        continue;
      }
      keep(first);
      if (full) break;
    }
    keep(line);
    if (full) break;
  }
  if (held !== null) keep(held);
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
