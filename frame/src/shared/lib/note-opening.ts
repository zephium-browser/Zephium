const FRONT_MATTER = /^---\r?\n(?:[\s\S]*?\r?\n)??(?:---|\.\.\.)[ \t]*(?:\r?\n|$)/u;
const SETEXT = /^ {0,3}(?:=+|-+)[ \t]*\r?$/u;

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

function lineEnd(text: string, start: number) {
  const end = text.indexOf("\n", start);
  return end < 0 ? text.length : end;
}

/** Title text and the first body offset, shared by live previews and Work covers. */
export function noteOpening(markdown: string) {
  let start = markdown.startsWith("---") ? (FRONT_MATTER.exec(markdown)?.[0].length ?? 0) : 0;
  while (start < markdown.length) {
    const end = lineEnd(markdown, start);
    const line = markdown.slice(start, end);
    const next = Math.min(end + 1, markdown.length);
    if (!line.trim()) {
      start = next;
      continue;
    }
    const marker = /^ {0,3}#{1,6}(?:[ \t]+|(?=\r?$))/u.exec(line);
    if (marker) {
      // Only a separate run of closing hashes is markup. Keep the hash in C#.
      const title = line
        .slice(marker[0].length)
        .trimEnd()
        .replace(/(?:^|[ \t])#+$/u, "");
      return { title, body: next };
    }
    const below = lineEnd(markdown, next);
    if (SETEXT.test(markdown.slice(next, below)) && paragraph(line))
      return { title: line.trim(), body: Math.min(below + 1, markdown.length) };
    break;
  }
  return { title: null, body: start };
}
