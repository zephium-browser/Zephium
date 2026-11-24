import type { Point } from "$shared/canvas";

/** Drawn; still being read; leading to where the agent is now; or what could not be read. */
export type LineState = "drawn" | "reading" | "live" | "refused";

/** One child's whole route from its parent, along the cable they share. */
export type Line = {
  from: string;
  to: string;
  d: string;
  state: LineState;
  /**
   * The way to the page the agent is on now, which the shimmer's band travels:
   * in along the cable to the part, then on along its row to the page.
   */
  band?: { d: string; phase: "in" | "on" };
};

export type Kid = { id: string; at: Point; state: LineState };

/** How far past the parent the cable turns to run down its children. */
const SPINE = 18;
/** How round the cable turns. */
const TURN = 12;
/** A quarter circle as one cubic. */
const ROUND = 0.5523;

/**
 * One child's route: level out of the parent, along the spine, and level
 * into the child, round at both turns. Children of one parent share the way
 * out and the spine, so their routes draw as one cable that each child
 * leaves in turn. A child too near the parent's level for two full turns
 * stays on the way out longer and turns tighter, inside its siblings' turn.
 */
function route(from: Point, to: Point, near: "from" | "to" = "from"): string {
  const rise = to.y - from.y;
  if (Math.abs(rise) < 0.5) return `M ${from.x},${from.y} L ${to.x},${to.y}`;
  const spine =
    near === "from"
      ? Math.min(from.x + SPINE, (from.x + to.x) / 2)
      : Math.max(to.x - SPINE, (from.x + to.x) / 2);
  const turn = Math.min(TURN, Math.abs(rise) / 2, spine - from.x, to.x - spine);
  const way = Math.sign(rise);
  const pull = turn * (1 - ROUND);
  return [
    `M ${from.x},${from.y}`,
    `L ${spine - turn},${from.y}`,
    `C ${spine - pull},${from.y} ${spine},${from.y + way * pull} ${spine},${from.y + way * turn}`,
    `L ${spine},${to.y - way * turn}`,
    `C ${spine},${to.y - way * pull} ${spine + pull},${to.y} ${spine + turn},${to.y}`,
    `L ${to.x},${to.y}`,
  ].join(" ");
}

/** The cable from a parent to its children. */
export function fan(parent: string, from: Point, kids: readonly Kid[]): Line[] {
  return kids.map((kid) => ({
    from: parent,
    to: kid.id,
    d: route(from, kid.at),
    state: kid.state,
  }));
}

/** One straight run along a row of things, from each to the next. */
export function row(
  parent: string,
  from: Point,
  kids: readonly (Kid & { width: number })[],
): Line[] {
  let at = from;
  let previous = parent;
  return kids.map((kid) => {
    const line = { from: previous, to: kid.id, d: route(at, kid.at), state: kid.state };
    at = { x: kid.at.x + kid.width, y: kid.at.y };
    previous = kid.id;
    return line;
  });
}

/**
 * The cable that gathers several ends into one thing and runs on down to
 * what hangs under it: every route shares the spine just before the thing,
 * so the ends come together the way a parent's children leave it.
 */
export function gather(
  target: Kid,
  ends: readonly { id: string; at: Point; state: LineState }[],
  under: readonly Kid[],
): Line[] {
  const spine = target.at.x - SPINE;
  return [
    ...ends.map((end) => ({
      from: end.id,
      to: target.id,
      d: route(end.at, target.at, "to"),
      state: end.state,
    })),
    ...under.map((kid) => ({
      from: target.id,
      to: kid.id,
      d: route({ x: spine - SPINE, y: target.at.y }, kid.at),
      state: kid.state,
    })),
  ];
}
