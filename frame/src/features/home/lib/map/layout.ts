import type { Destination, MapSearch } from "$domain/home";
import { gather, type BranchKind } from "./branches";
import { LEAD_SUBS, MAP, PITCH, ROWS } from "./size";

type Box = { x: number; y: number; width: number; height: number };

/** A subpage as the map draws it: one of the destination's own, or a section of the lead's read place. */
export type SubItem = {
  id: string;
  label: string;
  host: string | null;
  target: { kind: "sub"; id: string; sub: string } | { kind: "row"; row: string };
  /** Its page while it is open, or "" once it was opened and closed; null if never opened. */
  tab: string | null | "";
};

export type MapPiece =
  | {
      kind: "destination";
      stop: string;
      box: Box;
      destination: Destination;
      /** A picture tile, the lead of its branch; else a compact row. */
      form: "tile" | "row";
      /** The site the query named, its subpages always shown. */
      lead: boolean;
      branch: number;
      /** It has subpages to show beside its column. */
      expandable: boolean;
      expanded: boolean;
    }
  | { kind: "sub"; stop: string; box: Box; parent: string; branch: number; sub: SubItem }
  | { kind: "more"; stop: string; box: Box; parent: string; branch: number; count: number };

/** A column of stops on a branch, top to bottom: destinations, or one destination's subpages. */
type Column = {
  id: string;
  kind: "items" | "subs";
  branch: number;
  box: Box;
  stops: string[];
  /** The stop subpages grow from. */
  parent?: string;
};

/** What the map's destinations are, as one cable off the trunk. */
type Branch = {
  id: string;
  kind: BranchKind;
  /** The only branch: a short list rather than a tree. */
  only: boolean;
  count: number;
  /** Where its label stands, over its first column. */
  label: Box;
  /** Its cable's height. */
  level: number;
  /** Its destinations in reading order: by column, then top to bottom. */
  stops: string[];
};

export type MapLaid = {
  width: number;
  height: number;
  /** The trunk's height, from the map's top. */
  trunk: number;
  root: Box;
  /** The stop of the map's root: the request, as every search's head. */
  head: string;
  pieces: readonly MapPiece[];
  branches: readonly Branch[];
  columns: readonly Column[];
  /** The trunk first, then each branch's cable and its columns' spines. */
  paths: readonly { id: string; d: string }[];
  /** The trunk's first stretch, drawn while the results are still being read. */
  stub: Box | null;
  /** What is drawn, inside the room kept for it: the view frames this. */
  content: Box;
  /** Where the engine's own page stands while it asks the person to choose. */
  well?: Box;
};

/** The engine answered with a page only the person can get past: its consent or its check. */
export const needsPerson = (search: MapSearch) =>
  search.state === "failed" && (search.failure === "consent" || search.failure === "challenge");

/** Where the trunk was born; zero lets the branches centre it. */
export type MapBirth = { trunk: number };

const R = 8;
const round = (value: number) => Math.round(value * 100) / 100;
const tidy = (d: string) => d.replace(/-?\d+\.\d+/gu, (value) => String(round(Number(value))));

/**
 * A spine at `x` from where it leaves `level` to every centre in `centres`,
 * with a tick to `to` at each; curves where it leaves the level and at its ends.
 */
function spine(x: number, level: number, centres: readonly number[], to: number): string {
  if (!centres.length) return "";
  const top = Math.min(...centres);
  const bottom = Math.max(...centres);
  const parts: string[] = [];
  const arm = (end: number) => {
    const sign = end < level ? -1 : 1;
    const span = Math.abs(end - level);
    if (span < 2 * R) return `M${x} ${level}V${end}H${to}`;
    return `M${x - R} ${level}Q${x} ${level} ${x} ${level + sign * R}V${end - sign * R}Q${x} ${end} ${x + R} ${end}H${to}`;
  };
  if (top < level - 0.5) parts.push(arm(top));
  if (bottom > level + 0.5) parts.push(arm(bottom));
  for (const centre of centres)
    if (centre !== top && centre !== bottom) parts.push(`M${x} ${centre}H${to}`);
    else if (Math.abs(centre - level) <= 0.5) parts.push(`M${x} ${centre}H${to}`);
  return tidy(parts.join(""));
}

/** A soft cable from the fork at `x` on the trunk to a branch's level, then along it to `end`. */
function cable(x: number, trunk: number, level: number, end: number): string {
  if (Math.abs(level - trunk) < 1) return tidy(`M${x} ${trunk}H${end}`);
  const bend = x + MAP.arm / 2;
  return tidy(`M${x} ${trunk}C${bend} ${trunk} ${bend} ${level} ${x + MAP.arm} ${level}H${end}`);
}

const stopOf = (search: string, id: string) => `d:${search}/${id}`;
/** The element a destination's card and quick look grow from. */
export const cardId = (search: string, id: string) => `map:${search}/${id}`;
const subStopOf = (search: string, parent: string, sub: string) => `u:${search}/${parent}/${sub}`;

/** A destination's subpages as the map lists them: the lead's read sections once its place is held. */
export function subsOf(search: MapSearch, destination: Destination): SubItem[] {
  if (destination.id === search.lead && search.place?.rows.length)
    return search.place.rows.map((row) => ({
      id: `r-${row.id}`,
      label: row.label,
      host: row.host,
      target: { kind: "row", row: row.id },
      tab: tabOf(search, row.id, null),
    }));
  return destination.subpages.map((sub) => ({
    id: sub.id,
    label: sub.label,
    host: null,
    target: { kind: "sub", id: destination.id, sub: sub.id },
    tab: destination.subs.has(sub.id) ? (destination.subs.get(sub.id) ?? "") : null,
  }));
}

function tabOf(search: MapSearch, row: string, fallback: string | null): string | null | "" {
  const page = search.pages.find((one) => one.from?.kind === "row" && one.from.row === row);
  return page ? (page.tab ?? "") : fallback;
}

type Plan =
  | { kind: "items"; members: Destination[]; tile: boolean }
  | {
      kind: "subs";
      groups: { parent: Destination; subs: SubItem[]; more: number; centred: boolean }[];
    };

const rowsOf = (count: number) => count * MAP.row.height + (count - 1) * MAP.rowGap;
const subsHeight = (count: number) => count * MAP.sub.height + (count - 1) * MAP.subGap;

/**
 * A map from its search: the root at the left on the trunk, and a branch for
 * each kind of destination, the tree centred on the trunk. A branch's lead is
 * its best destination with a real picture, drawn as a tile; the rest are
 * compact rows in columns of three, in rank order. Subpages hang beside their site, pushing later columns of
 * that branch right. Nothing moves but what the person expands or what native
 * adds at a branch's end.
 */
export function mapLayout(
  search: MapSearch,
  birth: MapBirth,
  expanded: ReadonlySet<string>,
): MapLaid {
  const id = search.id;
  const head = `s:${id}`;
  const rootHeight = search.state === "failed" ? MAP.root.failed : MAP.root.minHeight;
  const gathered = gather(search.destinations, search.lead);
  if (!gathered.length && needsPerson(search)) {
    const trunk = Math.max(birth.trunk, MAP.well.height / 2);
    const root = { x: 0, y: trunk - rootHeight / 2, width: MAP.root.width, height: rootHeight };
    const left = MAP.root.width + MAP.trunk + MAP.arm;
    const well = { x: left, y: trunk - MAP.well.height / 2, ...MAP.well };
    const width = left + MAP.well.width;
    return {
      width,
      height: trunk * 2,
      trunk,
      root,
      head,
      pieces: [],
      branches: [],
      columns: [],
      paths: [{ id: "trunk", d: `M ${MAP.root.width} ${trunk} H ${left}` }],
      stub: null,
      content: { x: 0, y: well.y, width, height: MAP.well.height },
      well: { x: well.x, y: well.y, width: well.width, height: well.height },
    };
  }
  if (!gathered.length) {
    const reading = search.state === "reading";
    const trunk = Math.max(birth.trunk, rootHeight / 2);
    const root = { x: 0, y: trunk - rootHeight / 2, width: MAP.root.width, height: rootHeight };
    return {
      width: MAP.root.width + (reading ? MAP.stub : 0),
      height: Math.max(trunk * 2, rootHeight),
      trunk,
      root,
      head,
      pieces: [],
      branches: [],
      columns: [],
      paths: [],
      stub: reading ? { x: MAP.root.width, y: trunk, width: MAP.stub, height: 0 } : null,
      content: { ...root, width: MAP.root.width + (reading ? MAP.stub : 0) },
    };
  }
  const only = gathered.length === 1;
  const start = MAP.root.width + MAP.trunk + (only ? 0 : MAP.arm);

  // Each branch is laid out around its own cable first, then the branches are stacked.
  const drawn = gathered.map(({ kind, members }, branch) => {
    // The branch's lead is its best destination with a real picture, among its first few.
    const pictured = members.slice(0, ROWS + 1).find((one) => one.picture !== null);
    const tile = !!pictured && (members.length >= ROWS || only);
    const plans: Plan[] = [];
    const rest = tile ? members.filter((one) => one !== pictured) : members;
    const columns: Destination[][] = tile ? [[pictured!]] : [];
    for (let n = 0; n < rest.length; n += ROWS) columns.push(rest.slice(n, n + ROWS));
    columns.forEach((column, n) => {
      plans.push({ kind: "items", members: column, tile: tile && n === 0 });
      const groups = column.flatMap((parent) => {
        const subs = subsOf(search, parent);
        if (!subs.length) return [];
        if (parent.id === search.lead) {
          const shown = subs.slice(0, LEAD_SUBS);
          return [{ parent, subs: shown, more: subs.length - shown.length, centred: true }];
        }
        return expanded.has(`${id}/${parent.id}`)
          ? [{ parent, subs, more: 0, centred: false }]
          : [];
      });
      if (groups.length) plans.push({ kind: "subs", groups });
    });

    const pieces: MapPiece[] = [];
    const laidColumns: Column[] = [];
    const lines: Line[] = [];
    const stops: string[] = [];
    const level = 0;
    // Rows hang from the band's top, so a destination joining a column's end moves nothing.
    const band = rowsOf(tile ? ROWS : Math.min(ROWS, rest.length));
    let x = start;
    let spineEnd = start;
    let previous: { tops: Map<string, number>; right: number } = { tops: new Map(), right: 0 };
    for (const [n, plan] of plans.entries()) {
      const nodeX = x + MAP.spine;
      if (plan.kind === "items") {
        const size = plan.tile ? MAP.tile : MAP.row;
        const height = plan.tile ? MAP.tile.height : rowsOf(plan.members.length);
        const top = level - band / 2;
        const columnStops: string[] = [];
        const centres: number[] = [];
        const tops = new Map<string, number>();
        plan.members.forEach((destination, row) => {
          const box = {
            x: nodeX,
            y: top + row * (MAP.row.height + MAP.rowGap),
            width: size.width,
            height: size.height,
          };
          const stop = stopOf(id, destination.id);
          const lead = destination.id === search.lead;
          const subs = lead ? [] : subsOf(search, destination);
          pieces.push({
            kind: "destination",
            stop,
            box,
            destination,
            form: plan.tile ? "tile" : "row",
            lead,
            branch,
            expandable: subs.length > 0,
            expanded: lead || (subs.length > 0 && expanded.has(`${id}/${destination.id}`)),
          });
          columnStops.push(stop);
          centres.push(box.y + box.height / 2);
          tops.set(destination.id, box.y);
        });
        stops.push(...columnStops);
        laidColumns.push({
          id: `${branch}/${n}`,
          kind: "items",
          branch,
          box: { x, y: top, width: MAP.spine + size.width, height },
          stops: columnStops,
        });
        lines.push({ x, level, centres, to: nodeX });
        spineEnd = x;
        previous = { tops, right: nodeX + size.width };
        x += plan.tile ? PITCH.tile : PITCH.row;
        continue;
      }
      let floor = -Infinity;
      for (const group of plan.groups) {
        const parentStop = stopOf(id, group.parent.id);
        const count = group.subs.length + (group.more ? 1 : 0);
        const height = subsHeight(count);
        const parentTop = previous.tops.get(group.parent.id) ?? level;
        const parentHeight = pieces.find((piece) => piece.stop === parentStop)!.box.height;
        const parentLevel = parentTop + parentHeight / 2;
        const y = Math.max(group.centred ? parentLevel - height / 2 : parentTop, floor);
        const columnStops: string[] = [];
        const centres: number[] = [];
        const at = (k: number) => ({
          x: nodeX,
          y: y + k * (MAP.sub.height + MAP.subGap),
          ...MAP.sub,
        });
        group.subs.forEach((sub, k) => {
          const box = at(k);
          const stop = subStopOf(id, group.parent.id, sub.id);
          pieces.push({ kind: "sub", stop, box, parent: parentStop, branch, sub });
          columnStops.push(stop);
          centres.push(box.y + MAP.sub.height / 2);
        });
        if (group.more) {
          const box = at(group.subs.length);
          const stop = subStopOf(id, group.parent.id, "more");
          pieces.push({ kind: "more", stop, box, parent: parentStop, branch, count: group.more });
          columnStops.push(stop);
          centres.push(box.y + MAP.sub.height / 2);
        }
        lines.push({ from: previous.right, y: parentLevel, to: x });
        lines.push({ x, level: parentLevel, centres, to: nodeX });
        floor = y + height + MAP.rowGap;
        laidColumns.push({
          id: `${branch}/${n}/${group.parent.id}`,
          kind: "subs",
          branch,
          box: { x, y, width: MAP.spine + MAP.sub.width, height },
          stops: columnStops,
          parent: parentStop,
        });
      }
      x += PITCH.sub;
    }
    const above = -Math.min(...pieces.map((piece) => piece.box.y));
    const below = Math.max(...pieces.map((piece) => piece.box.y + piece.box.height));
    return {
      kind,
      count: members.length,
      pieces,
      columns: laidColumns,
      lines,
      stops,
      above,
      below,
      spineEnd,
    };
  });

  const stack =
    drawn.reduce((sum, one) => sum + MAP.label + one.above + one.below, 0) +
    (drawn.length - 1) * MAP.branchGap;
  // One branch runs on the trunk itself; several are centred round it.
  const trunk = only
    ? Math.max(birth.trunk, MAP.label + drawn[0]!.above, rootHeight / 2)
    : Math.max(birth.trunk, stack / 2, rootHeight / 2);
  const root = { x: 0, y: trunk - rootHeight / 2, width: MAP.root.width, height: rootHeight };
  const fork = MAP.root.width + MAP.trunk;
  const pieces: MapPiece[] = [];
  const columns: Column[] = [];
  const branches: Branch[] = [];
  const paths: { id: string; d: string }[] = [
    { id: "trunk", d: `M${MAP.root.width} ${trunk}H${only ? drawn[0]!.spineEnd : fork}` },
  ];
  let top = only ? trunk - drawn[0]!.above - MAP.label : trunk - stack / 2;
  drawn.forEach((one, n) => {
    const level = top + MAP.label + one.above;
    const shift = (box: Box): Box => ({ ...box, y: box.y + level });
    for (const piece of one.pieces) pieces.push({ ...piece, box: shift(piece.box) });
    for (const column of one.columns) columns.push({ ...column, box: shift(column.box) });
    const right = Math.max(...one.pieces.map((piece) => piece.box.x + piece.box.width));
    branches.push({
      id: `${id}/${one.kind}`,
      kind: one.kind,
      only,
      count: one.count,
      label: { x: start + MAP.spine, y: top, width: right - start - MAP.spine, height: MAP.label },
      level,
      stops: one.stops,
    });
    const cableD = only ? "" : cable(fork, trunk, level, one.spineEnd);
    paths.push({
      id: `branch-${n}`,
      d: cableD + one.lines.map((line) => drawLine(line, level)).join(""),
    });
    top = level + one.below + MAP.branchGap;
  });
  const extent = pieces.reduce<{ right: number; bottom: number }>(
    (most, piece) => ({
      right: Math.max(most.right, piece.box.x + piece.box.width),
      bottom: Math.max(most.bottom, piece.box.y + piece.box.height),
    }),
    { right: root.width, bottom: root.y + root.height },
  );
  const contentTop = Math.min(root.y, ...branches.map((one) => one.label.y));
  return {
    width: Math.ceil(extent.right),
    height: Math.ceil(Math.max(extent.bottom, trunk * 2)),
    trunk,
    root,
    head,
    pieces,
    branches,
    columns,
    paths,
    stub: null,
    content: {
      x: 0,
      y: contentTop,
      width: Math.ceil(extent.right),
      height: Math.ceil(extent.bottom - contentTop),
    },
  };
}

/** A line of a branch, laid out around level zero. */
type Line =
  | { x: number; level: number; centres: number[]; to: number }
  | { from: number; y: number; to: number };

const drawLine = (line: Line, dy: number) =>
  "from" in line
    ? tidy(`M${line.from} ${line.y + dy}H${line.to}`)
    : spine(
        line.x,
        line.level + dy,
        line.centres.map((centre) => centre + dy),
        line.to,
      );
