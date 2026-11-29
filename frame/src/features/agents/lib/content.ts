import { totalHeight, windowFor } from "$shared/lib/virtual-window.svelte";

export const DIFF_LINES = 2000;
export const ATTACHMENT_LIMIT = 8;

export function diffLines(diff: string, expanded: boolean) {
  const lines = diff.split("\n", expanded ? undefined : DIFF_LINES + 1);
  const truncated = !expanded && lines.length > DIFF_LINES;
  if (truncated) lines.pop();
  return { lines, truncated };
}

export function outputLines(output: string) {
  if (!output) return { first: "", rest: "" };
  let end = -1;
  for (let line = 0; line < 12; line += 1) {
    end = output.indexOf("\n", end + 1);
    if (end === -1) return { first: output, rest: "" };
  }
  return { first: output.slice(0, end), rest: output.slice(end + 1) };
}

export function transcriptWindow(
  offsets: readonly number[],
  scrollTop: number,
  viewport: number,
  pinned: boolean,
) {
  const total = totalHeight(offsets);
  const top = pinned ? Math.max(0, total - viewport) : scrollTop;
  const window = windowFor(offsets, top, viewport, 16);
  const budget = 60;
  if (window.last - window.first <= budget) return window;
  const first = pinned ? window.last - budget : window.first;
  const last = first + budget;
  return { first, last, before: offsets[first] ?? 0, after: total - (offsets[last] ?? 0) };
}
