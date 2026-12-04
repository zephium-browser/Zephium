import type { Direction } from "$shared/canvas";
import type { MapLaid } from "./layout";

export type MapMoves = Partial<Record<Direction | "home" | "end", string>>;

/** The lead's profiles: down into the row from the lead, along it, and up or on out of it. */
function socialKeys(laid: MapLaid, moves: Map<string, MapMoves>) {
  const row = laid.social;
  const lead = laid.pieces.find((piece) => piece.kind === "destination" && piece.lead);
  if (!row.length || !lead) return;
  const own = moves.get(lead.stop) ?? {};
  const after = own.down;
  moves.set(lead.stop, { ...own, down: row[0]!.stop });
  row.forEach((one, n) =>
    moves.set(one.stop, {
      up: lead.stop,
      ...(after ? { down: after } : {}),
      ...(n > 0 ? { left: row[n - 1]!.stop } : own.left ? { left: own.left } : {}),
      ...(n < row.length - 1 ? { right: row[n + 1]!.stop } : own.right ? { right: own.right } : {}),
      home: row[0]!.stop,
      end: row.at(-1)!.stop,
    }),
  );
}

/**
 * The path, like the branches it is drawn as: right from the search to its
 * first page and on to each page's first tab, left back to where a page was
 * opened from, up and down among pages opened from the same one. The handle
 * sits under the search.
 */
function pathKeys(laid: MapLaid, moves: Map<string, MapMoves>) {
  const pages = laid.pieces.filter((piece) => piece.kind === "page");
  const handle = laid.handle;
  if (handle) {
    const head = moves.get(laid.head) ?? {};
    moves.set(laid.head, { ...head, down: handle.stop });
    const below = moves.get(handle.stop) ?? {};
    moves.set(handle.stop, {
      ...below,
      up: laid.head,
      ...(handle.shown && head.right ? { right: head.right } : {}),
    });
  }
  if (!pages.length) return;
  const kids = (parent: string) => pages.filter((page) => page.parent === parent);
  const first = kids(laid.head)[0];
  if (first) moves.set(laid.head, { ...moves.get(laid.head), right: first.stop });
  if (first && handle) moves.set(handle.stop, { ...moves.get(handle.stop), right: first.stop });
  const ends = { home: pages[0]!.stop, end: pages.at(-1)!.stop };
  for (const page of pages) {
    const siblings = kids(page.parent);
    const at = siblings.indexOf(page);
    const right = kids(page.stop)[0];
    moves.set(page.stop, {
      left: page.parent,
      ...(right ? { right: right.stop } : {}),
      ...(at > 0 ? { up: siblings[at - 1]!.stop } : {}),
      ...(at < siblings.length - 1 ? { down: siblings[at + 1]!.stop } : {}),
      ...ends,
    });
  }
}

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
  // Straight across from the search stands the site it named, when it named one.
  const lead = laid.pieces.find((piece) => piece.kind === "destination" && piece.lead)?.stop;
  const across = lead ?? order[0];
  moves.set(laid.head, across ? { right: across } : {});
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
  pathKeys(laid, moves);
  socialKeys(laid, moves);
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
