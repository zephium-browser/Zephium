export type Point = { x: number; y: number };

/**
 * The one line style of every canvas: straight segments that turn only at
 * right angles, on a small radius, thin and quiet.
 */
const LINE = { radius: 8, arrow: 4.5 } as const;
/** Lines sharing a trunk leave it this far apart, so no two draw the same pixels. */
const ELBOW = 12;

/**
 * An orthogonal polyline as an SVG path with rounded elbows. A corner takes
 * the whole of a segment that ends the line and half of one it shares with
 * another corner, so a short stub still turns on its full radius.
 */
export function roundedPath(points: readonly Point[], radius: number = LINE.radius): string {
  const list = points.filter(
    (point, index) =>
      index === 0 || point.x !== points[index - 1]!.x || point.y !== points[index - 1]!.y,
  );
  if (!list.length) return "";
  const first = list[0]!;
  let d = `M ${first.x},${first.y}`;
  for (let index = 1; index < list.length - 1; index++) {
    const prev = list[index - 1]!;
    const at = list[index]!;
    const next = list[index + 1]!;
    const inLength = Math.hypot(at.x - prev.x, at.y - prev.y);
    const outLength = Math.hypot(next.x - at.x, next.y - at.y);
    const r = Math.min(
      radius,
      index === 1 ? inLength : inLength / 2,
      index === list.length - 2 ? outLength : outLength / 2,
    );
    const straight =
      (prev.x === at.x && at.x === next.x) || (prev.y === at.y && at.y === next.y) || r <= 0;
    if (straight) {
      d += ` L ${at.x},${at.y}`;
      continue;
    }
    const a = {
      x: at.x - ((at.x - prev.x) / inLength) * r,
      y: at.y - ((at.y - prev.y) / inLength) * r,
    };
    const b = {
      x: at.x + ((next.x - at.x) / outLength) * r,
      y: at.y + ((next.y - at.y) / outLength) * r,
    };
    d += ` L ${a.x},${a.y} Q ${at.x},${at.y} ${b.x},${b.y}`;
  }
  const last = list.at(-1)!;
  if (list.length > 1) d += ` L ${last.x},${last.y}`;
  return d;
}

/**
 * Lines from one point to several ends, as a fork: level ends straight
 * across, the rest up or down a trunk from the same branch point, each side
 * a bus whose later lines leave the trunk where the one before turned away,
 * so no two lines ever draw the same pixels.
 */
export function branch(start: Point, trunk: number, ends: readonly Point[]): Point[][] {
  const out: Point[][] = [];
  let stub = false;
  ends.forEach((end, index) => {
    if (end.y !== start.y) return;
    out[index] = [start, end];
    stub = true;
  });
  for (const direction of [-1, 1]) {
    const side = ends
      .map((end, index) => ({ end, index }))
      .filter(({ end }) => Math.sign(end.y - start.y) === direction)
      .sort((a, b) => direction * (a.end.y - b.end.y));
    let joint: Point | undefined;
    for (const { end, index } of side) {
      if (!joint) {
        const from = stub ? { x: trunk - ELBOW, y: start.y } : start;
        out[index] = [from, { x: trunk, y: start.y }, { x: trunk, y: end.y }, end];
        stub = true;
      } else out[index] = [joint, { x: trunk, y: end.y }, end];
      joint = { x: trunk, y: end.y - direction * ELBOW };
    }
  }
  return out;
}

/**
 * Lines from several starts into one end: the mirror of a fork, each line
 * running level to the collector and joining the trunk into the end.
 */
export function merge(starts: readonly Point[], collector: number, end: Point): Point[][] {
  return branch(
    { x: -end.x, y: end.y },
    -collector,
    starts.map((start) => ({ x: -start.x, y: start.y })),
  ).map((route) => route.map((point) => ({ x: -point.x, y: point.y })).reverse());
}

export type Side = "top" | "right" | "bottom" | "left";
const OUT: Record<Side, readonly [number, number]> = {
  top: [0, -1],
  right: [1, 0],
  bottom: [0, 1],
  left: [-1, 0],
};

/**
 * A tie between two things nothing laid out, as a cable: it leaves each side
 * square to it and turns only at right angles, never cutting across.
 */
export function tieRoute(from: Point, fromSide: Side, to: Point, toSide: Side): Point[] {
  const STUB = 20;
  const [ax, ay] = OUT[fromSide];
  const [bx, by] = OUT[toSide];
  const a = { x: from.x + ax * STUB, y: from.y + ay * STUB };
  const b = { x: to.x + bx * STUB, y: to.y + by * STUB };
  const across = (side: Side) => side === "left" || side === "right";
  let middle: Point[];
  // A middle behind either stub would run back across that end's own card;
  // the line then turns through the gap between the two ends instead.
  const behind = (value: number, stub: number, out: number) => (value - stub) * out < 0;
  if (across(fromSide) && across(toSide)) {
    const x = Math.round((a.x + b.x) / 2);
    if (behind(x, a.x, ax) || behind(x, b.x, bx)) {
      const y = Math.round((a.y + b.y) / 2);
      middle = [
        { x: a.x, y },
        { x: b.x, y },
      ];
    } else
      middle = [
        { x, y: a.y },
        { x, y: b.y },
      ];
  } else if (!across(fromSide) && !across(toSide)) {
    const y = Math.round((a.y + b.y) / 2);
    if (behind(y, a.y, ay) || behind(y, b.y, by)) {
      const x = Math.round((a.x + b.x) / 2);
      middle = [
        { x, y: a.y },
        { x, y: b.y },
      ];
    } else
      middle = [
        { x: a.x, y },
        { x: b.x, y },
      ];
  } else middle = across(fromSide) ? [{ x: b.x, y: a.y }] : [{ x: a.x, y: b.y }];
  if (Math.abs(from.y - to.y) < 1 && across(fromSide) && ax === -bx && (to.x - from.x) * ax > 0)
    return [from, to];
  return [from, a, ...middle, b, to];
}

/** Between two ends that no longer stand where their layout put them: across, down, across. */
export function elbow(from: Point, to: Point): Point[] {
  if (Math.abs(from.y - to.y) < 1) return [from, to];
  if (Math.abs(from.x - to.x) < 1) return [from, to];
  const x = to.x > from.x + 24 ? Math.round((from.x + to.x) / 2) : from.x + 24;
  return to.x > from.x + 24
    ? [from, { x, y: from.y }, { x, y: to.y }, to]
    : [
        from,
        { x, y: from.y },
        { x, y: (from.y + to.y) / 2 },
        { x: to.x - 24, y: (from.y + to.y) / 2 },
        { x: to.x - 24, y: to.y },
        to,
      ];
}

/** A line as its layout routed it, and where it truly meets the corners of its two ends. */
export type Route = {
  points: readonly Point[];
  from: Point;
  to: Point;
  laid: { source: Point; target: Point };
};

/**
 * A routed line follows its route while both ends stand where the layout put
 * them, moves with them when they move together, and takes an elbow between
 * where they stand once one moves alone.
 */
export function routedPoints(route: Route, source?: Point, target?: Point): readonly Point[] {
  if (!source || !target) return route.points;
  const da = { x: source.x - route.laid.source.x, y: source.y - route.laid.source.y };
  const db = { x: target.x - route.laid.target.x, y: target.y - route.laid.target.y };
  const still = (d: Point) => Math.abs(d.x) < 0.5 && Math.abs(d.y) < 0.5;
  if (still(da) && still(db)) return route.points;
  if (Math.abs(da.x - db.x) < 0.5 && Math.abs(da.y - db.y) < 0.5)
    return route.points.map((point) => ({ x: point.x + da.x, y: point.y + da.y }));
  return elbow(
    { x: source.x + route.from.x, y: source.y + route.from.y },
    { x: target.x + route.to.x, y: target.y + route.to.y },
  );
}

/**
 * A line between two points, square to their sides when they are given and
 * else across, down and across: the route to draw with `roundedPath`.
 */
export function connect(from: Point, to: Point, sides?: { from: Side; to: Side }): Point[] {
  return sides ? tieRoute(from, sides.from, to, sides.to) : elbow(from, to);
}

/** An open arrowhead on a route's last segment, pointing where it ends. */
export function arrowPath(points: readonly Point[], size: number = LINE.arrow): string {
  const end = points.at(-1);
  const before = [...points]
    .reverse()
    .find((point) => end && (point.x !== end.x || point.y !== end.y));
  if (!end || !before) return "";
  const length = Math.hypot(end.x - before.x, end.y - before.y);
  const ux = (end.x - before.x) / length;
  const uy = (end.y - before.y) / length;
  const back = { x: end.x - ux * size, y: end.y - uy * size };
  const wing = (sign: number) => ({ x: back.x - uy * size * sign, y: back.y + ux * size * sign });
  const [a, b] = [wing(1), wing(-1)];
  return `M ${a.x},${a.y} L ${end.x},${end.y} L ${b.x},${b.y}`;
}

/** Where a line's label sits: on its longest straight stretch, beside the middle of it. */
export function labelSpot(points: readonly Point[]): (Point & { along: "x" | "y" }) | null {
  let best: { a: Point; b: Point; length: number } | null = null;
  for (let index = 1; index < points.length; index++) {
    const a = points[index - 1]!;
    const b = points[index]!;
    const length = Math.hypot(b.x - a.x, b.y - a.y);
    if (!best || length > best.length) best = { a, b, length };
  }
  if (!best || best.length < 1) return null;
  const along = Math.abs(best.b.x - best.a.x) >= Math.abs(best.b.y - best.a.y) ? "x" : "y";
  return { x: (best.a.x + best.b.x) / 2, y: (best.a.y + best.b.y) / 2, along };
}
