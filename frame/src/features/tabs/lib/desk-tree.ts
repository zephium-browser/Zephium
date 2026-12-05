import type { SidebarDisplayUnit } from "./sidebar-model";
import { homeDisplayUnits } from "./sidebar-model";

/** Where a row's branch line comes from, and the lines of its ancestors that pass beside it. */
export type Branch = {
  /** The parent's mark centre, from the row's own start. */
  x: number;
  /** Where the line stops, just short of the row's own mark. */
  to: number;
  /** No sibling follows: the line turns into the row and stops. */
  last: boolean;
  /** Ancestors' lines still running past this row, at their own centres. */
  rails: readonly number[];
};

/** The desk row's mark, from the start of a page row stepped in under it. */
const DESK_X = -2;
/** A row's mark starts here at depth 0; each step in moves it one indent. */
const MARK_START = 8;
const MARK = 16;
const INDENT = 20;
const GAP = 3;

/** Where a tree row's contents start, so its line has room to turn in. */
const treeInset = (depth: number) => MARK_START + depth * INDENT;
const parentX = (depth: number) => (depth === 0 ? DESK_X : treeInset(depth - 1) + MARK / 2);

/**
 * A desk's pages as its tree: the one place a desk's tabs become rows with
 * branches. A page's parent is the search it was found by (the tab's own
 * `search`), named even for its one page; the desk's recorded path
 * (`$domain/desk-path`) slots in here. A page found by no search hangs
 * straight from the desk.
 */
export function deskTree(
  units: readonly SidebarDisplayUnit[],
  activeId: string | null,
): { units: SidebarDisplayUnit[]; branches: Map<string, Branch> } {
  const rows = homeDisplayUnits(units, activeId, true, true);
  const branches = new Map<string, Branch>();
  const lastAt = rows.map((unit, index) => {
    for (let next = index + 1; next < rows.length; next++) {
      const depth = rows[next]!.depth;
      if (depth === unit.depth) return false;
      if (depth < unit.depth) return true;
    }
    return true;
  });
  const open: boolean[] = [];
  rows.forEach((unit, index) => {
    const depth = unit.depth;
    open.length = depth;
    const rails: number[] = [];
    for (let level = 0; level < depth; level++) if (open[level]) rails.push(parentX(level));
    branches.set(unit.key, {
      x: parentX(depth),
      to: treeInset(depth) - GAP,
      last: lastAt[index]!,
      rails,
    });
    open[depth] = !lastAt[index];
  });
  return { units: rows, branches };
}
