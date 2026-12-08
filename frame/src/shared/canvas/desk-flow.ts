import { overlaps, snap, type Rect } from "./lanes";
import type { Point } from "./lines";

/*
 * The desk's one rule set. A desk is a thread of runs (a search, an agent
 * request) read in the order they were started. Exactly one run stands open;
 * every other one folds to a stack of the same size in one column at the
 * open run's left, the newest at the top. Starting a run opens it; opening a
 * stack by hand opens that one until the next start. Whatever the person adds
 * lands under the open run, in the row of things already added there.
 */

/** A folded run's stack, the column's gaps, and the room around the open run. */
export const FLOW = {
  stack: { width: 248, height: 88 },
  gap: 20,
  /** From the column of stacks across to the open run. */
  aside: 56,
  /** Between the open run and what the person adds under it. */
  below: 48,
  /** Between the things in the row under the open run. */
  row: 32,
} as const;

/** An overview longer than a row reads as a page of stacks, at most this wide. */
const SHEET = { row: 6, columns: 8, aspect: 2.2 } as const;

export type FlowRun = {
  key: string;
  /** When it was started, in ms since the epoch. */
  at: number;
};

/**
 * The run drawn open: the one the person opened since the last start, else
 * the newest started; a tie goes to the one listed later.
 */
export function openRun(runs: readonly FlowRun[], picked: string | null): string | null {
  if (picked && runs.some((run) => run.key === picked)) return picked;
  let newest: FlowRun | null = null;
  for (const run of runs) if (!newest || run.at >= newest.at) newest = run;
  return newest?.key ?? null;
}

/** Every run but the open one, newest first: the column's order from the top. */
export function foldedOrder(runs: readonly FlowRun[], open: string | null): string[] {
  return runs
    .map((run, index) => ({ run, index }))
    .filter(({ run }) => run.key !== open)
    .sort((a, b) => b.run.at - a.run.at || b.index - a.index)
    .map(({ run }) => run.key);
}

/**
 * Which runs started since the last look: a key not seen before is a start,
 * except on the first look, when everything already there is history.
 */
export class FlowStarts {
  private seen = new Set<string>();
  private looked = false;

  /** The newest run among those that appeared since the last call, if any did. */
  started(runs: readonly FlowRun[]): string | null {
    let fresh: FlowRun | null = null;
    for (const run of runs) {
      if (this.seen.has(run.key)) continue;
      this.seen.add(run.key);
      if (this.looked && (!fresh || run.at >= fresh.at)) fresh = run;
    }
    if (runs.length) this.looked = true;
    return fresh?.key ?? null;
  }

  reset() {
    this.seen.clear();
    this.looked = false;
  }
}

/**
 * The column of stacks: one `FLOW.stack` each, newest at the top, its right
 * edge `FLOW.aside` left of the open run, the top stack's middle level with
 * `level` (the open run's head).
 */
export function stackColumn(
  keys: readonly string[],
  anchor: Point,
  level: number,
): Map<string, Rect> {
  const { width, height } = FLOW.stack;
  const x = anchor.x - FLOW.aside - width;
  const top = snap(level - height / 2);
  return new Map(
    keys.map((key, index) => [key, { x, y: top + index * (height + FLOW.gap), width, height }]),
  );
}

/** Every stack as a page read along its rows, oldest first, for the overview. */
export function stackSheet(keys: readonly string[]): Map<string, Rect> {
  const { width, height } = FLOW.stack;
  const columns =
    keys.length > SHEET.row
      ? Math.min(
          SHEET.columns,
          Math.ceil(
            Math.sqrt((keys.length * SHEET.aspect * (height + FLOW.gap)) / (width + FLOW.gap)),
          ),
        )
      : Math.max(1, keys.length);
  return new Map(
    keys.map((key, index) => [
      key,
      {
        x: (index % columns) * (width + FLOW.gap),
        y: Math.floor(index / columns) * (height + FLOW.gap),
        width,
        height,
      },
    ]),
  );
}

/**
 * Where the open run starts: at `origin`, moved down past anything of the
 * person's it would cover, `FLOW.below` clear of it. The person's things
 * never move for a run.
 */
export function anchorBelow(
  size: { width: number; height: number },
  taken: readonly Rect[],
  origin: Point = { x: 0, y: 0 },
): Point {
  const { width, height } = size;
  const sorted = [...taken].sort((a, b) => a.y - b.y);
  let y = origin.y;
  for (let moved = true; moved;) {
    moved = false;
    for (const other of sorted)
      if (overlaps({ x: origin.x, y, width, height }, other, FLOW.below / 2)) {
        y = snap(other.y + other.height + FLOW.below);
        moved = true;
      }
  }
  return { x: origin.x, y };
}

/**
 * Where something the person adds lands, as its top-left: under the open run,
 * level with its start, after whatever already stands in that row; with no
 * run open, at `fallback`. Always on free ground.
 */
export function insertionPoint(
  open: Rect | null,
  size: { width: number; height: number },
  taken: readonly Rect[],
  fallback: Point,
): Point {
  const start = open ? { x: open.x, y: snap(open.y + open.height + FLOW.below) } : fallback;
  const { width, height } = size;
  let x = start.x;
  for (let tries = taken.length + 1; tries > 0; tries -= 1) {
    const box = { x, y: start.y, width, height };
    const hit = taken
      .filter((other) => overlaps(box, other, FLOW.row / 2))
      .sort((a, b) => b.x + b.width - (a.x + a.width))[0];
    if (!hit) break;
    x = snap(hit.x + hit.width + FLOW.row);
  }
  return { x, y: start.y };
}
