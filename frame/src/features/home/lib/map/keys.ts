import type { Direction } from "$shared/canvas";
import type { MapLaid } from "./layout";

export type MapMoves = Partial<Record<Direction | "home" | "end", string>>;

/**
 * Where each key goes from every stop of a map, along its tree: right from
 * the root into the first station, across stations by the nearest row, into
 * subpages from the destination they belong to, and back.
 */
export function mapKeys(laid: MapLaid): Map<string, MapMoves> {
  const centre = new Map<string, number>();
  for (const piece of laid.pieces) centre.set(piece.stop, piece.box.y + piece.box.height / 2);
  const stations = laid.columns.filter((one) => one.kind === "lead" || one.kind === "station");
  const subColumns = new Map<number, string[]>();
  for (const column of laid.columns)
    if (column.kind === "subs" || column.kind === "leadSubs") {
      const held = subColumns.get(column.box.x) ?? [];
      held.push(...column.stops);
      subColumns.set(column.box.x, held);
    }
  const stationOf = new Map<string, number>();
  stations.forEach((column, n) => column.stops.forEach((stop) => stationOf.set(stop, n)));
  const nearest = (stops: readonly string[], y: number) =>
    stops.reduce<string | null>(
      (best, stop) =>
        best === null || Math.abs(centre.get(stop)! - y) < Math.abs(centre.get(best)! - y)
          ? stop
          : best,
      null,
    );
  const destinations = stations.flatMap((column) => column.stops);
  const moves = new Map<string, MapMoves>();
  const first = stations[0]?.stops[0];
  moves.set(laid.head, first ? { right: first } : {});
  stations.forEach((column, n) => {
    column.stops.forEach((stop, k) => {
      const y = centre.get(stop)!;
      const own = laid.columns.find((one) => one.parent === stop);
      const next = stations[n + 1];
      const before = stations[n - 1];
      const right = own?.stops[0] ?? (next ? nearest(next.stops, y) : null);
      const left = before ? nearest(before.stops, y) : laid.head;
      moves.set(stop, {
        ...(right ? { right } : {}),
        ...(left ? { left } : {}),
        ...(k > 0 ? { up: column.stops[k - 1]! } : {}),
        ...(k < column.stops.length - 1 ? { down: column.stops[k + 1]! } : {}),
        home: destinations[0]!,
        end: destinations.at(-1)!,
      });
    });
  });
  for (const column of laid.columns) {
    if (!column.parent) continue;
    const across = subColumns.get(column.box.x) ?? column.stops;
    const after = stations[(stationOf.get(column.parent) ?? -1) + 1];
    for (const stop of column.stops) {
      const at = across.indexOf(stop);
      const right = after ? nearest(after.stops, centre.get(stop)!) : null;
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
  return moves;
}
