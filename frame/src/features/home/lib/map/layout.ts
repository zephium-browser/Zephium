import type { Destination, MapSearch } from "$domain/home";
import type { MapNetwork } from "$shared/ipc/bindings";
import { gather, type BranchKind } from "./branches";
import { handleBox, handleStop, layPath, pathOf, type Handle, type PathPiece } from "./path";
import { needsPerson, pictured, restKey } from "./root";
import { subsOf, type SubItem } from "./subs";
import { fork as forkLines, route, TURN } from "./route";
import {
  LEAD_SUBS,
  LIST_ROWS,
  MAP,
  MIN_SHOWN,
  ONE_ROW,
  PITCH,
  READING_BAND,
  REST,
  ROWS,
} from "./size";

type Box = { x: number; y: number; width: number; height: number };

export type MapPiece =
  | {
      kind: "destination";
      stop: string;
      box: Box;
      destination: Destination;
      /** The site the query named; a picture tile, the lead of its branch; else a page card. */
      form: "lead" | "tile" | "row";
      /** The site the query named, its subpages always shown. */
      lead: boolean;
      branch: number;
      /** It has subpages to show beside its column. */
      expandable: boolean;
      expanded: boolean;
    }
  | { kind: "sub"; stop: string; box: Box; parent: string; branch: number; sub: SubItem }
  | { kind: "more"; stop: string; box: Box; parent: string; branch: number; count: number }
  | PathPiece;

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
  /** The rest of the results, waiting behind More. */
  rest: { stop: string; box: Box; count: number } | null;
  /** What is drawn, inside the room kept for it: the view frames this. */
  content: Box;
  /** Where the engine's own page stands while it asks the person to choose. */
  well?: Box;
  /** The results folded under the search once a page was opened from it, or shown again. */
  handle: Handle | null;
  /** The named site's profiles, a row of marks along the foot of its card. */
  social: readonly Social[];
};

export type Social = { network: MapNetwork; stop: string; box: Box };

const socialStop = (search: string, network: MapNetwork) => `x:${search}/${network}`;

/** The profiles' row along the foot of the lead's card, one square mark each. */
function socialOf(search: MapSearch, pieces: readonly MapPiece[]): Social[] {
  const lead = pieces.find((piece) => piece.kind === "destination" && piece.lead);
  if (!lead || lead.kind !== "destination" || lead.form !== "lead") return [];
  const { size, gap, inset } = MAP.social;
  return search.social.map((network, n) => ({
    network,
    stop: socialStop(search.id, network),
    box: {
      x: lead.box.x + inset + n * (size + gap),
      y: lead.box.y + lead.box.height - inset - size,
      width: size,
      height: size,
    },
  }));
}

/** Where the trunk was born; zero lets the branches centre it. */
export type MapBirth = { trunk: number };

/**
 * A column's spine at `x`: where the branch's level crosses it, down or up to
 * every centre in `centres`, with a run to `to` at each.
 */
function spine(x: number, level: number, centres: readonly number[], to: number): string {
  if (!centres.length) return "";
  const top = Math.min(...centres);
  const bottom = Math.max(...centres);
  const parts: string[] = [];
  const arm = (end: number) =>
    route([
      { x: x - TURN, y: level },
      { x, y: level },
      { x, y: end },
      { x: to, y: end },
    ]);
  if (top < level - 0.5) parts.push(arm(top));
  if (bottom > level + 0.5) parts.push(arm(bottom));
  for (const centre of centres)
    if ((centre !== top && centre !== bottom) || Math.abs(centre - level) <= 0.5)
      parts.push(
        route([
          { x, y: centre },
          { x: to, y: centre },
        ]),
      );
  return parts.join(" ");
}

const stopOf = (search: string, id: string) => `d:${search}/${id}`;
const subStopOf = (search: string, parent: string, sub: string) => `u:${search}/${parent}/${sub}`;

type Plan =
  | { kind: "items"; members: Destination[]; form: "lead" | "tile" | "row" }
  | {
      kind: "subs";
      groups: { parent: Destination; subs: SubItem[]; more: number }[];
    };

const rowsOf = (count: number) => count * MAP.row.height + (count - 1) * MAP.rowGap;
const subsHeight = (count: number) => count * MAP.sub.height + (count - 1) * MAP.subGap;
const BAND = rowsOf(ROWS);
const sizeOf = (form: "lead" | "tile" | "row") =>
  form === "lead" ? MAP.lead : form === "tile" ? MAP.tile : MAP.row;

/**
 * How much of a map shows at rest: on a wide window, more of each branch; and
 * the tallest it may stand and still be read without zooming.
 */
export type MapRoom = { wide: boolean; tall?: number };
/** How a map is fitted to its room: how many pages, and which branches stand as tiles. */
type Fit = { most: number; tiles: boolean; branches?: number };

/**
 * What a map shows: the site it names, then its pages in rank order, a few
 * of each kind and a few in all, so it is read at a glance; the rest wait
 * behind More. With `all`, every one.
 */
function shownOf(
  search: MapSearch,
  all: boolean,
  room: MapRoom = { wide: false },
  most: number = room.wide ? REST.wide.most : REST.narrow.most,
  branches = Infinity,
): { gathered: Shown[]; hidden: number } {
  const gathered = joined(gather(search.destinations, search.lead), branches);
  if (all) return { gathered, hidden: 0 };
  const kinds = new Map<string, BranchKind>();
  for (const { kind, members } of gathered) for (const one of members) kinds.set(one.id, kind);
  const deep = gathered.some((one) => one.deep);
  // A few of each kind keep a mixed map varied; a map of one kind, or the pages
  // later branches joined, show as many as fit.
  const mixed = room.wide ? REST.wide.each : REST.narrow.each;
  const eachOf = (kind: BranchKind) =>
    gathered.length > 1 && !(deep && kind === "pages") ? mixed : most;
  const count = new Map<BranchKind, number>();
  const kept = new Set<string>(search.lead ? [search.lead] : []);
  let hidden = 0;
  for (const one of search.destinations) {
    if (one.id === search.lead) continue;
    const kind = kinds.get(one.id) ?? "pages";
    const held = count.get(kind) ?? 0;
    if (kept.size - (search.lead ? 1 : 0) >= most || held >= eachOf(kind)) {
      hidden += 1;
      continue;
    }
    count.set(kind, held + 1);
    kept.add(one.id);
  }
  return {
    gathered: gathered
      .map((one) => ({ ...one, members: one.members.filter((member) => kept.has(member.id)) }))
      .filter(({ members }) => members.length),
    hidden,
  };
}

/** The branch holding the site the query names moves to the middle, the rest keep their order. */
function centred(gathered: readonly Shown[], lead: string | null): Shown[] {
  const at = gathered.findIndex((one) => one.members.some((member) => member.id === lead));
  if (at < 0 || gathered.length < 3) return [...gathered];
  const rest = gathered.filter((_, n) => n !== at);
  const middle = Math.floor(rest.length / 2);
  return [...rest.slice(0, middle), gathered[at]!, ...rest.slice(middle)];
}

/** A branch as the map shows it; `deep` when later branches joined it as More pages. */
type Shown = { kind: BranchKind; members: Destination[]; deep?: boolean };

/**
 * Past `limit` branches, the later ones join one More pages branch at the
 * foot, in rank order and three deep, so the map grows across, not down.
 */
function joined(gathered: readonly Shown[], limit: number): Shown[] {
  if (gathered.length <= limit) return [...gathered];
  const kept = gathered.filter((one) => one.kind !== "pages").slice(0, Math.max(1, limit - 1));
  const rest = gathered.filter((one) => !kept.includes(one));
  const members = rest.flatMap((one) => one.members).sort((a, b) => a.rank - b.rank);
  return [...kept, { kind: "pages", members, deep: true }];
}

/**
 * A map from its search: the root at the left on the trunk, and a branch for
 * each kind of destination, the tree centred on the trunk. The site the query
 * names leads, large, with its sections as chips; a branch's lead with a real
 * picture stands as a tile; every other page is a card that says what is in
 * it, two to a column, or one row when the branch is short. A branch's cable
 * runs along its first row, so the second row hangs from it. The rest of the
 * results wait behind More, at the foot. Nothing moves but what the person
 * expands or shows, or what native adds at a branch's end.
 */
export function mapLayout(
  search: MapSearch,
  birth: MapBirth,
  expanded: ReadonlySet<string>,
  room: MapRoom = { wide: false },
  path: "path" | "results" = "results",
): MapLaid {
  if (path === "path") {
    const laid = pathLayout(search);
    if (laid) return laid;
  }
  const all = expanded.has(restKey(search.id));
  const most: number = room.wide ? REST.wide.most : REST.narrow.most;
  let laid = layOnce(search, birth, expanded, room, { most, tiles: true });
  if (all || !room.tall) return laid;
  // Too tall to read at rest: later branches lose their tiles, then join More
  // pages, then the last pages wait behind More.
  const branches = gather(search.destinations, search.lead).length;
  const joins = Array.from({ length: Math.max(0, branches - JOINED) }, (_, n) => ({
    most,
    tiles: false,
    branches: branches - n - 1,
  }));
  const least = Math.min(branches, JOINED);
  for (const fit of [{ most, tiles: false }, ...joins, ...fits(most, least)]) {
    if (laid.content.height <= room.tall) break;
    laid = layOnce(search, birth, expanded, room, fit);
  }
  return laid;
}

/** The fewest branches a map keeps before its pages wait behind More. */
const JOINED = 3;

/** The search's own height: a picture of its results page over its words, or a plate. */
const rootHeightOf = (search: MapSearch) =>
  search.state === "failed"
    ? MAP.root.failed
    : pictured(search)
      ? MAP.root.picture + MAP.root.words
      : MAP.root.minHeight;

/** The handle on the search for a map whose results a path stands in front of. */
function handleOf(search: MapSearch, root: Box, shown: boolean): Handle | null {
  if (!search.destinations.length || !pathOf(search).length) return null;
  return {
    stop: handleStop(search.id),
    box: handleBox(root),
    count: search.destinations.length,
    shown,
  };
}

/**
 * A search once the person opened a page from it: the search, its results
 * folded into one handle under it, and the path they took to its right.
 * Null when there is no path to draw.
 */
function pathLayout(search: MapSearch): MapLaid | null {
  const trees = pathOf(search);
  if (!trees.length) return null;
  const rootHeight = rootHeightOf(search);
  const handleRoom = search.destinations.length ? MAP.handle.gap + MAP.handle.height : 0;
  const trunk = Math.max(rootHeight / 2, MAP.page.height / 2);
  const root = { x: 0, y: trunk - rootHeight / 2, width: MAP.root.width, height: rootHeight };
  const { pieces, paths } = layPath(search, trees, root, trunk);
  const right = Math.max(root.width, ...pieces.map((piece) => piece.box.x + piece.box.width));
  const bottom = Math.max(
    root.y + root.height + handleRoom,
    ...pieces.map((piece) => piece.box.y + piece.box.height),
  );
  const top = Math.min(root.y, ...pieces.map((piece) => piece.box.y));
  return {
    width: Math.ceil(right),
    height: Math.ceil(Math.max(bottom, trunk * 2)),
    trunk,
    root,
    head: `s:${search.id}`,
    pieces,
    branches: [],
    columns: [],
    paths,
    stub: null,
    rest: null,
    content: { x: 0, y: top, width: Math.ceil(right), height: Math.ceil(bottom - top) },
    handle: handleOf(search, root, false),
    social: [],
  };
}

const fits = (most: number, branches: number): Fit[] =>
  Array.from({ length: Math.max(0, most - MIN_SHOWN) }, (_, n) => ({
    most: most - n - 1,
    tiles: false,
    branches,
  }));

function layOnce(
  search: MapSearch,
  birth: MapBirth,
  expanded: ReadonlySet<string>,
  room: MapRoom,
  fit: Fit,
): MapLaid {
  const id = search.id;
  const head = `s:${id}`;
  const rootHeight = rootHeightOf(search);
  const shown = shownOf(search, expanded.has(restKey(id)), room, fit.most, fit.branches);
  const { hidden } = shown;
  const gathered = centred(shown.gathered, search.lead);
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
      rest: null,
      content: { x: 0, y: well.y, width, height: MAP.well.height },
      well: { x: well.x, y: well.y, width: well.width, height: well.height },
      handle: null,
      social: [],
    };
  }
  if (!gathered.length) {
    const reading = search.state === "reading";
    const trunk = Math.max(birth.trunk, rootHeight / 2);
    const root = { x: 0, y: trunk - rootHeight / 2, width: MAP.root.width, height: rootHeight };
    const handle = handleOf(search, root, true);
    const bottom = handle ? handle.box.y + handle.box.height : root.y + root.height;
    return {
      width: MAP.root.width + (reading ? MAP.stub : 0),
      height: Math.max(trunk * 2, bottom),
      trunk,
      root,
      head,
      pieces: [],
      branches: [],
      columns: [],
      paths: [],
      stub: reading ? { x: MAP.root.width, y: trunk, width: MAP.stub, height: 0 } : null,
      rest: null,
      // The results handle under the search is drawn too: what stands clear of the map clears it.
      content: {
        ...root,
        width: MAP.root.width + (reading ? MAP.stub : 0),
        height: bottom - root.y,
      },
      handle,
      social: [],
    };
  }
  const only = gathered.length === 1 && !hidden;
  const start = MAP.root.width + MAP.trunk + (only ? 0 : MAP.arm);

  // Each branch is laid out around its own cable first, then the branches are stacked.
  const drawn = gathered.map(({ kind, members, deep }, branch) => {
    const lead = members.find((one) => one.id === search.lead);
    // The branch's lead is its best destination with a real picture, among its first few.
    const pictured = lead
      ? undefined
      : members.slice(0, ROWS + 1).find((one) => one.picture !== null);
    const tile =
      !!pictured &&
      (only || (members.length > ROWS && (fit.tiles || (branch === 0 && !search.lead))));
    const first = lead ?? (tile ? pictured : undefined);
    const others = first ? members.filter((one) => one !== first) : members;
    const plans: Plan[] = [];
    const columns: { members: Destination[]; form: "lead" | "tile" | "row" }[] = first
      ? [{ members: [first], form: lead ? "lead" : "tile" }]
      : [];
    const tall = !!first || others.length > ONE_ROW;
    // A list of one kind stands deeper, a block rather than a strip off the window's edge.
    const per = !tall ? 1 : gathered.length === 1 || deep ? LIST_ROWS : ROWS;
    for (let n = 0; n < others.length; n += per)
      columns.push({ members: others.slice(n, n + per), form: "row" });
    for (const column of columns) {
      plans.push({ kind: "items", ...column });
      const groups = column.members.flatMap((parent) => {
        const isLead = parent.id === search.lead;
        if (!isLead && !expanded.has(`${id}/${parent.id}`)) return [];
        const subs = subsOf(search, parent).slice(0, isLead ? LEAD_SUBS : undefined);
        return subs.length ? [{ parent, subs, more: 0 }] : [];
      });
      if (groups.length) plans.push({ kind: "subs", groups });
    }

    const pieces: MapPiece[] = [];
    const laidColumns: Column[] = [];
    const lines: Line[] = [];
    const stops: string[] = [];
    // The cable runs along the first row; a column's second row hangs below it.
    const level = 0;
    const top = level - MAP.row.height / 2;
    let x = start;
    let spineEnd = start;
    let previous: { tops: Map<string, number>; right: number } = { tops: new Map(), right: 0 };
    for (const [n, plan] of plans.entries()) {
      const nodeX = x + MAP.spine;
      if (plan.kind === "items") {
        const size = sizeOf(plan.form);
        const height = plan.form === "row" ? rowsOf(plan.members.length) : size.height;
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
          const isLead = destination.id === search.lead;
          const subs = isLead ? [] : subsOf(search, destination);
          pieces.push({
            kind: "destination",
            stop,
            box,
            destination,
            form: plan.form,
            lead: isLead,
            branch,
            expandable: subs.length > 0,
            expanded: subs.length > 0 && expanded.has(`${id}/${destination.id}`),
          });
          columnStops.push(stop);
          centres.push(box.y + MAP.row.height / 2);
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
        x += plan.form === "lead" ? PITCH.lead : plan.form === "tile" ? PITCH.tile : PITCH.row;
        continue;
      }
      let floor = -Infinity;
      for (const group of plan.groups) {
        const parentStop = stopOf(id, group.parent.id);
        const count = group.subs.length + (group.more ? 1 : 0);
        const height = subsHeight(count);
        const parentTop = previous.tops.get(group.parent.id) ?? top;
        const parentLevel = parentTop + MAP.row.height / 2;
        const y = Math.max(parentTop, floor);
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
    const below = Math.max(
      tall ? top + BAND : level,
      ...pieces.map((piece) => piece.box.y + piece.box.height),
    );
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

  const restBand = hidden ? MAP.rest.height + MAP.branchGap : 0;
  const stack =
    drawn.reduce((sum, one) => sum + MAP.label + one.above + one.below, 0) +
    (drawn.length - 1) * MAP.branchGap +
    restBand;
  // One branch runs on the trunk itself; several are centred round it, and a
  // map taller than its reading room hangs from a root that stays where it was.
  // The site the query names stands on the trunk itself, straight across from the search.
  const official = drawn.findIndex((one) =>
    one.pieces.some((piece) => piece.kind === "destination" && piece.lead),
  );
  const officialLevel =
    official < 0
      ? null
      : drawn
          .slice(0, official)
          .reduce((sum, one) => sum + MAP.label + one.above + one.below + MAP.branchGap, 0) +
        MAP.label +
        drawn[official]!.above;
  const trunk = only
    ? Math.max(birth.trunk, MAP.label + drawn[0]!.above, rootHeight / 2)
    : officialLevel !== null
      ? Math.max(birth.trunk, officialLevel, rootHeight / 2)
      : Math.max(birth.trunk, Math.min(stack / 2, READING_BAND / 2), rootHeight / 2);
  const root = { x: 0, y: trunk - rootHeight / 2, width: MAP.root.width, height: rootHeight };
  const fork = MAP.root.width + MAP.trunk;
  const pieces: MapPiece[] = [];
  const columns: Column[] = [];
  const branches: Branch[] = [];
  const paths: { id: string; d: string }[] = only
    ? [
        {
          id: "trunk",
          d: route([
            { x: MAP.root.width, y: trunk },
            { x: drawn[0]!.spineEnd, y: trunk },
          ]),
        },
      ]
    : [];
  const levels: number[] = [];
  let top = only
    ? trunk - drawn[0]!.above - MAP.label
    : officialLevel !== null
      ? trunk - officialLevel
      : Math.max(0, trunk - stack / 2);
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
    levels.push(level);
    paths.push({
      id: `branch-${n}`,
      d: one.lines.map((line) => drawLine(line, level)).join(" "),
    });
    top = level + one.below + MAP.branchGap;
  });
  let rest: MapLaid["rest"] = null;
  if (hidden) {
    const box = { x: start + MAP.spine, y: top, width: MAP.rest.width, height: MAP.rest.height };
    rest = { stop: `r:${id}`, box, count: hidden };
    paths.push({ id: "rest", d: "" });
  }
  // One fork off the trunk feeds every branch, and the rest at the foot.
  if (!only) {
    const ends = drawn.map((one, n) => ({ x: one.spineEnd, y: levels[n]! }));
    if (rest) ends.push({ x: rest.box.x, y: rest.box.y + rest.box.height / 2 });
    const cables = forkLines({ x: MAP.root.width, y: trunk }, fork + MAP.arm / 2, ends);
    drawn.forEach((_, n) => {
      const path = paths.find((one) => one.id === `branch-${n}`)!;
      path.d = `${cables[n]} ${path.d}`.trim();
    });
    if (rest) paths.find((one) => one.id === "rest")!.d = cables.at(-1)!;
  }
  const handle = handleOf(search, root, true);
  const extent = [
    ...pieces.map((piece) => piece.box),
    ...(rest ? [rest.box] : []),
    ...(handle ? [handle.box] : []),
  ].reduce<{
    right: number;
    bottom: number;
  }>(
    (most, box) => ({
      right: Math.max(most.right, box.x + box.width),
      bottom: Math.max(most.bottom, box.y + box.height),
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
    rest,
    handle,
    social: socialOf(search, pieces),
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
    ? route([
        { x: line.from, y: line.y + dy },
        { x: line.to, y: line.y + dy },
      ])
    : spine(
        line.x,
        line.level + dy,
        line.centres.map((centre) => centre + dy),
        line.to,
      );
