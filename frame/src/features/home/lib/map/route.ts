import { branch, roundedPath, type Point } from "$shared/canvas";

/**
 * Every line search draws passes through here, so the desk's one line style
 * can replace it in one place: straight runs, right-angle turns on a small radius.
 */
export const TURN = 8;

const round = (value: number) => Math.round(value * 100) / 100;

/** One line through `points`, turning only at right angles. */
export const route = (points: readonly Point[]) =>
  roundedPath(
    points.map((point) => ({ x: round(point.x), y: round(point.y) })),
    TURN,
  );

/**
 * Lines from `start` to each end, parting on one bus at `bus`: an end level
 * with the start runs straight; the rest turn down or up the bus and across.
 */
export const fork = (start: Point, bus: number, ends: readonly Point[]) =>
  branch(start, bus, ends).map((points) => route(points));
