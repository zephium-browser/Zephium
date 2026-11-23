import { curvePath, type Point } from "$shared/canvas";

export type LineState = "drawn" | "reading" | "refused";

/**
 * One stroke of a tree's lines. A branch leads to one node (`to`); a trunk
 * (`to` null) is the one stroke a parent's children share. `full` is the
 * whole way from the parent to the node, drawn over the rest while it is lit.
 */
export type Line = {
  from: string;
  to: string | null;
  d: string;
  state: LineState;
  full: string | null;
};

export type Kid = { id: string; at: Point; state: LineState };

/** How round a trunk turns into a branch. */
const CORNER = 10;
/** Ends closer than this are level. */
const LEVEL = 0.5;

const STRENGTH: Record<LineState, number> = { drawn: 2, reading: 1, refused: 0 };
const ORDER: readonly LineState[] = ["refused", "reading", "drawn"];

const p = (x: number, y: number) => `${x},${y}`;

/** The way from a parent to one child along the trunk, for the stroke drawn while it is lit. */
function elbow(from: Point, trunk: number, to: Point): string {
  if (Math.abs(to.y - from.y) < LEVEL) return `M ${p(from.x, from.y)} L ${p(to.x, to.y)}`;
  const side = to.y > from.y ? 1 : -1;
  const r = Math.min(CORNER, Math.abs(to.y - from.y) / 2, trunk - from.x, to.x - trunk);
  return [
    `M ${p(from.x, from.y)}`,
    `L ${p(trunk - r, from.y)}`,
    `Q ${p(trunk, from.y)} ${p(trunk, from.y + side * r)}`,
    `L ${p(trunk, to.y - side * r)}`,
    `Q ${p(trunk, to.y)} ${p(trunk + r, to.y)}`,
    `L ${p(to.x, to.y)}`,
  ].join(" ");
}

/**
 * The lines from a parent to its children: one soft curve to a single child;
 * for several, one trunk halfway across the gap and a short branch into each,
 * so a column of twenty children costs one stroke down, not twenty.
 */
export function fan(parent: string, from: Point, kids: readonly Kid[]): Line[] {
  const only = kids.length === 1 ? kids[0] : undefined;
  if (only)
    return [
      { from: parent, to: only.id, d: curvePath(from, only.at), state: only.state, full: null },
    ];
  if (!kids.length) return [];
  const x = kids[0]!.at.x;
  const trunk = from.x + (x - from.x) / 2;
  const ys = kids.map((kid) => kid.at.y);
  const top = Math.min(from.y, ...ys);
  const bottom = Math.max(from.y, ...ys);
  const r = Math.min(CORNER, (bottom - top) / 2, trunk - from.x, x - trunk);
  const kidAt = (y: number) => ys.some((one) => Math.abs(one - y) < LEVEL);
  const parentAtTop = Math.abs(top - from.y) < LEVEL;
  const parentAtBottom = Math.abs(bottom - from.y) < LEVEL;
  // The parent's stem turns into the trunk where no child is level with it.
  const stem =
    parentAtTop && !kidAt(top)
      ? `M ${p(from.x, from.y)} L ${p(trunk - r, from.y)} Q ${p(trunk, from.y)} ${p(trunk, from.y + r)}`
      : parentAtBottom && !kidAt(bottom)
        ? `M ${p(from.x, from.y)} L ${p(trunk - r, from.y)} Q ${p(trunk, from.y)} ${p(trunk, from.y - r)}`
        : `M ${p(from.x, from.y)} L ${p(trunk, from.y)}`;
  const start = parentAtTop && kidAt(top) ? top : top + r;
  const end = parentAtBottom && kidAt(bottom) ? bottom : bottom - r;
  const down = end > start ? ` M ${p(trunk, start)} L ${p(trunk, end)}` : "";
  const state = ORDER[Math.max(...kids.map((kid) => STRENGTH[kid.state]))]!;
  const lines: Line[] = [{ from: parent, to: null, d: stem + down, state, full: null }];
  for (const kid of kids) {
    const { y } = kid.at;
    // A child at an end of the trunk the parent is not at is where the trunk turns.
    const turn =
      !parentAtTop && Math.abs(y - top) < LEVEL
        ? r
        : !parentAtBottom && Math.abs(y - bottom) < LEVEL
          ? -r
          : 0;
    const d = turn
      ? `M ${p(trunk, y + turn)} Q ${p(trunk, y)} ${p(trunk + r, y)} L ${p(kid.at.x, y)}`
      : `M ${p(trunk, y)} L ${p(kid.at.x, y)}`;
    lines.push({ from: parent, to: kid.id, d, state: kid.state, full: elbow(from, trunk, kid.at) });
  }
  return lines;
}
