import type { Direction } from "$shared/canvas";
import type { MapLaid } from "./layout";

export type MapMoves = Partial<Record<Direction | "home" | "end", string>>;

/**
 * Where each key goes from every stop of a map, along its branches: right
 * from the root into the first branch, across a branch's columns by the
 * nearest row, up and down a column and on into the branch above or below,
 * into subpages from the site they hang off, and back. Home and End go to the
 * first and last destination in branch order.
 */
export function mapKeys(laid: MapLaid): Map<string, MapMoves> {
  const boxes = new Map(laid.pieces.map((piece) => [piece.stop, piece.box]));
  const centreY = (stop: string) => boxes.get(stop)!.y + boxes.get(stop)!.height / 2;
  const nearest = (stops: readonly string[], at: (stop: string) => number, to: number) =>
    stops.reduce<string | null>(
      (best, stop) =>
        best === null || Math.abs(at(stop) - to) < Math.abs(at(best) - to) ? stop : best,
      null,
    );
  const items = laid.branches.map((_, branch) =>
    laid.columns.filter((column) => column.kind === "items" && column.branch === branch),
  );
  const order = laid.branches.flatMap((branch) => branch.stops);
  const moves = new Map<string, MapMoves>();
  moves.set(laid.head, order[0] ? { right: order[0] } : {});
  const ends = order.length ? { home: order[0]!, end: order.at(-1)! } : {};
  // Up or down off a column's end goes to the nearest stop of the branch beside it.
  const beside = (branch: number, step: 1 | -1, x: number) => {
    const columns = items[branch + step];
    if (!columns?.length) return null;
    const column = columns.reduce((best, one) =>
      Math.abs(one.box.x - x) < Math.abs(best.box.x - x) ? one : best,
    );
    return step > 0 ? column.stops[0]! : column.stops.at(-1)!;
  };
  items.forEach((columns, branch) => {
    columns.forEach((column, n) => {
      column.stops.forEach((stop, k) => {
        const own = laid.columns.find((one) => one.parent === stop);
        const next = columns[n + 1];
        const before = columns[n - 1];
        const right = own?.stops[0] ?? (next ? nearest(next.stops, centreY, centreY(stop)) : null);
        const left = before ? nearest(before.stops, centreY, centreY(stop)) : laid.head;
        const up = k > 0 ? column.stops[k - 1]! : beside(branch, -1, column.box.x);
        const down =
          k < column.stops.length - 1 ? column.stops[k + 1]! : beside(branch, 1, column.box.x);
        moves.set(stop, {
          ...(right ? { right } : {}),
          ...(left ? { left } : {}),
          ...(up ? { up } : {}),
          ...(down ? { down } : {}),
          ...ends,
        });
      });
    });
  });
  for (const column of laid.columns) {
    if (column.kind !== "subs" || !column.parent) continue;
    const across = laid.columns
      .filter(
        (one) => one.kind === "subs" && one.box.x === column.box.x && one.branch === column.branch,
      )
      .flatMap((one) => one.stops);
    const after = items[column.branch]?.find((one) => one.box.x > column.box.x);
    for (const stop of column.stops) {
      const at = across.indexOf(stop);
      const right = after ? nearest(after.stops, centreY, centreY(stop)) : null;
      moves.set(stop, {
        left: column.parent,
        ...(right ? { right } : {}),
        ...(at > 0 ? { up: across[at - 1]! } : {}),
        ...(at < across.length - 1 ? { down: across[at + 1]! } : {}),
        home: across[0]!,
        end: across.at(-1)!,
      });
    }
  }
  const rest = laid.rest;
  if (rest) {
    const last = items.at(-1)?.[0]?.stops.at(-1) ?? laid.head;
    moves.set(rest.stop, { up: last, left: laid.head, ...ends });
    for (const column of items.at(-1) ?? [])
      for (const stop of column.stops) {
        const own = moves.get(stop);
        if (own && !own.down) own.down = rest.stop;
      }
  }
  return moves;
}
