import * as m from "$shared/i18n/messages";
import { activeAsk, answerChoices } from "$domain/desk-agents";
import { wayOn } from "./agent";
import { bounds, overlaps, snap, type Direction, type FocusStop, type Point } from "$shared/canvas";
import { deskThingKey, type DeskElement, type DeskPlacement, type DeskThing } from "$domain/desks";
import type { MapNetwork } from "$shared/ipc/bindings";
import type {
  Also,
  Entry,
  Inside,
  MapSearch,
  Opened,
  Place,
  ResultsPage,
  Row,
  Search,
} from "$domain/home";
import {
  live,
  type AgentAsk,
  type AgentFound,
  type AgentMade,
  type AgentPart,
  type AgentRequest,
  type AgentVisit,
} from "$domain/desk-agents";
import { ELEMENT } from "./elements";
import { fan, gather, row, type Kid, type Line, type LineState } from "./fan";
import type { HomeIntent } from "./intent";
import type { MapMoves } from "./map/keys";
import type { MapLaid, MapPiece } from "./map/layout";

/** Every size a node is drawn at. The nodes read these, so the layout is the drawing. */
export const SIZE = {
  request: { width: 184, height: 64 },
  results: { width: 224, sheet: 140, caption: 36, row: 40 },
  site: { width: 256, sheet: 144, caption: 50, social: 34, row: 56 },
  result: { width: 256, height: 46 },
  section: { width: 192, height: 36 },
  child: { width: 184, height: 30 },
  page: { width: 168, sheet: 105, caption: 38 },
  more: { width: 112, height: 28 },
  address: { width: 224, height: 60 },
  folded: { width: 448, height: 40 },
  day: { width: 224, height: 32 },
} as const;

/** Each column's width: the request, its results page, the results, and what grew from them. */
const WIDTHS = [184, 224, 256, 192, 184, 168] as const;
const COLUMN_GAP = 40;
/** Where each column of a lane starts. */
export const COLUMNS: readonly number[] = WIDTHS.map((_, index) =>
  WIDTHS.slice(0, index).reduce((x, width) => x + width + COLUMN_GAP, 0),
);
const DEEPEST = WIDTHS.length - 1;

const LANE_GAP = 56;
const FOLDED_GAP = 2;
const DAY_GAP = 56;
const AFTER_DAY = 16;
const SECTION_GAP = 0;
const CHILD_GAP = 2;
const RESULT_GAP = 2;
const PICTURE_GAP = 16;
/** More room where a column passes from one parent's children to the next's. */
const GROUP_GAP = 16;
/** A menu's first children before the rest of what it holds. */
export const MENU_FIRST = 7;

type Box = { x: number; y: number; width: number; height: number };

/** Where a trail's words end and its marks begin; a day's name stands on it. */
export const AXIS = SIZE.request.width + 8;

type OnPlace = { search: Search; place: Place };

export type HomeNode =
  | { kind: "request"; id: string; box: Box; search: Search; day: string }
  | { kind: "results"; id: string; box: Box; search: Search; results: ResultsPage }
  | (OnPlace & { kind: "site"; id: string; box: Box; social: readonly MapNetwork[] })
  | (OnPlace & {
      kind: "section";
      id: string;
      box: Box;
      row: Row;
      /** A link the site offers to act on rather than a section of it. */
      action: boolean;
      /** Its children are drawn beside it. */
      open: boolean;
      /** How many it holds, said beside its label, or null. */
      count: number | null;
      /** Its inside as native reads it, while it is not drawn as children: being read, or refused. */
      inside: Inside | null;
      /** The page the person came back from was opened here. */
      marked: boolean;
    })
  | { kind: "child"; id: string; box: Box; search: Search; row: Row; marked: boolean }
  | { kind: "result"; id: string; box: Box; search: Search; also: Also }
  | { kind: "page"; id: string; box: Box; search: Search; page: Opened }
  | {
      kind: "more";
      id: string;
      box: Box;
      /** How many more it shows, or 0 when it hides them again. */
      count: number;
    }
  | (OnPlace & { kind: "pending"; id: string; box: Box })
  | { kind: "address"; id: string; box: Box; entry: Entry & { kind: "address" } }
  | { kind: "folded"; id: string; box: Box; search: Search; day: string }
  | { kind: "day"; id: string; box: Box; day: DeskDay; today: string }
  | { kind: "lines"; id: string; box: Box; lines: readonly Line[] }
  | { kind: "agent"; id: string; box: Box; request: AgentRequest; day: string }
  | { kind: "part"; id: string; box: Box; request: AgentRequest; part: AgentPart }
  | {
      kind: "visit";
      id: string;
      box: Box;
      request: AgentRequest;
      visit: AgentVisit;
      /** What was found on it, said under it in place of its title. */
      found: AgentFound | null;
      /** Pages of its part past those drawn. */
      more: number;
    }
  | { kind: "reply"; id: string; box: Box; request: AgentRequest }
  | { kind: "made"; id: string; box: Box; request: AgentRequest; made: AgentMade }
  | { kind: "ask"; id: string; box: Box; request: AgentRequest; ask: AgentAsk; review: boolean }
  | { kind: "way"; id: string; box: Box; request: AgentRequest }
  | { kind: "agentFolded"; id: string; box: Box; request: AgentRequest; day: string }
  | { kind: "element"; id: string; box: Box; element: DeskElement }
  | { kind: "map"; id: string; box: Box; search: MapSearch; laid: MapLaid }
  | { kind: "chip"; id: string; box: Box; search: MapSearch; day: string };

/** A request to the agent as the desk lays it, among the searches. */
type AgentEntry = { kind: "agent"; id: string; at: number; request: AgentRequest };
export type DeskEntry = Entry | AgentEntry;
export type DeskDay = { key: string; entries: readonly DeskEntry[] };

/** What Enter or a double click does on a stop. */
type Activate =
  | HomeIntent
  | { kind: "more"; key: string }
  | { kind: "open"; search: string }
  | { kind: "detail"; stop: string }
  | { kind: "menu"; search: string; row: string }
  | { kind: "menuAll"; search: string; row: string }
  | { kind: "edit"; element: string }
  | null;

/** What a stop is, for the keyboard: what Enter does, and where each arrow goes along the tree. */
type Stop = FocusStop & {
  activate: Activate;
  /** The node the stop is drawn on. */
  node: string;
  /** Where each arrow goes along the tree; an arrow with none goes by where things stand. */
  moves: Partial<Record<Direction, string>>;
  /** A section whose children can be shown here or read, and whether they are shown. */
  fold?: { search: string; row: string; menu: boolean; open: boolean };
};

export type Laid = {
  nodes: readonly HomeNode[];
  stops: readonly Stop[];
  /** The stop the keyboard starts on. */
  first: string | null;
  /** Each entry's room on the canvas, the nodes drawn for it, and what to show first of it. */
  lanes: Readonly<Record<string, LaidLane>>;
  /** Each node's parent on its tree. */
  parents: ReadonlyMap<string, string>;
  height: number;
};

export type LaidLane = {
  thing?: DeskThing;
  placement?: DeskPlacement;
  root?: string;
  box: Box;
  /** Where the lane starts, which nothing drawn in it changes. */
  top: number;
  /** What must stay in sight while it is in front: the words asked, and an agent's reply. */
  head: Box;
  /** What the view takes in when it goes to the lane: all of it, and the room it grows into. */
  reach: Box;
  nodes: readonly string[];
  first: string | null;
  focus?: Box;
};

export type View = {
  /** Places showing their sections past the main ones, by `search/place`. */
  expanded: ReadonlySet<string>;
  /** The searches drawn as trees. */
  open: readonly string[];
  /** The search the keyboard and the first view go to. */
  lead: string | null;
  /** Which menu sections show what they hold, by `search/row`, and `/all` for all of it. */
  shown: ReadonlySet<string>;
  /** The row a page was opened from, marked on return. */
  marked: { search: string; entry: string } | null;
  /** Pictures along each part of a request with its result beside its words, or 0 with it under them. */
  beside?: number;
  reviewAsk?: boolean;
  placement?: (thing: DeskThing) => DeskPlacement | undefined;
  /** What the person put on the desk themselves. */
  elements?: readonly DeskElement[];
  /** How tall a thing put on the desk was last drawn, once it has been. */
  drawnHeight?: (element: string) => number | undefined;
  /** Lays a map out; it arrives with the map host, and a map waits for it. */
  map?: { lay: (search: MapSearch) => { laid: MapLaid; keys: Map<string, MapMoves> } };
  /**
   * How tall the room is at actual size, under the field and over the foot:
   * folded searches under the one in front stop where they would pass it.
   */
  stackRoom?: number;
};

/** The key in `expanded` that shows every folded search under the one in front. */
export const FOLDED_STACK = "folded-stack";

/** The strip a thing is held by: its kind and its name. */
const ELEMENT_HEAD = 44;
const ELEMENT_HEIGHT_LIMIT = 4000;

/** A node before it is placed: its size, where lines meet it, and what grows from it. */
type Branch = {
  id: string;
  width: number;
  height: number;
  /** Where lines leave and meet it, from its top. */
  port: number;
  gap: number;
  /** How the line into it is drawn. */
  line: LineState;
  kids: Branch[];
  make: (box: Box) => HomeNode;
  stop?: Omit<Stop, "rect" | "node" | "moves">;
  /** The keyboard starts here: the row a page came back from, or the one that was asked for. */
  start?: "marked" | "asked";
  /** Stands level with its first child even when that leaves room above it: a site with its sections. */
  align?: boolean;
  /** Stops in a row inside the node beside its own: a site's profiles. */
  extra?: (box: Box) => Omit<Stop, "node" | "moves">[];
};

const leaf = (branch: Omit<Branch, "kids" | "gap" | "line"> & Partial<Branch>): Branch => ({
  kids: [],
  gap: RESULT_GAP,
  line: "drawn",
  ...branch,
});

const all = (branches: readonly Branch[]): Set<string> =>
  new Set(
    branches.flatMap(function walk(branch): string[] {
      return [branch.id, ...branch.kids.flatMap(walk)];
    }),
  );

function pageBranch(search: Search, page: Opened): Branch {
  const { width, sheet, caption } = SIZE.page;
  const id = `o:${search.id}/${page.id}`;
  return leaf({
    id,
    width,
    height: sheet + caption,
    port: sheet / 2,
    gap: PICTURE_GAP,
    make: (box) => ({ kind: "page", id, box, search, page }),
    stop: { id, activate: { kind: "page", search: search.id, page: page.id } },
  });
}

const fromRow = (pages: readonly Opened[], place: string, row: string) =>
  pages.filter(
    (page) => page.from?.kind === "row" && page.from.place === place && page.from.row === row,
  );

const isMarked = (view: View, search: Search, row: string) =>
  view.marked?.search === search.id && view.marked.entry === row;

function childBranch(search: Search, place: Place, row: Row, child: Row, view: View): Branch {
  const id = `i:${search.id}/${row.id}/${child.id}`;
  const marked = isMarked(view, search, child.id);
  return leaf({
    id,
    ...SIZE.child,
    port: SIZE.child.height / 2,
    gap: CHILD_GAP,
    kids: fromRow(search.pages, place.id, child.id).map((page) => pageBranch(search, page)),
    make: (box) => ({ kind: "child", id, box, search, row: child, marked }),
    stop: { id, activate: { kind: "row", search: search.id, row: child.id } },
    ...(marked ? { start: "marked" as const } : {}),
  });
}

function moreBranch(id: string, count: number, activate: Activate, gap: number): Branch {
  return leaf({
    id,
    ...SIZE.more,
    port: SIZE.more.height / 2,
    gap,
    make: (box) => ({ kind: "more", id, box, count }),
    stop: { id, activate },
  });
}

function sectionBranch(
  search: Search,
  place: Place,
  row: Row,
  action: boolean,
  view: View,
): Branch {
  const id = `p:${search.id}/${place.id}/${action ? `action:${row.id}` : row.id}`;
  const key = `${search.id}/${row.id}`;
  const held = row.menu ? (view.shown.has(key) ? row.inside : null) : row.inside;
  const listed = held?.state === "open" ? held.rows : [];
  const rest =
    row.menu && !view.shown.has(`${key}/all`) ? Math.max(0, listed.length - MENU_FIRST) : 0;
  const kids = [
    ...fromRow(search.pages, place.id, row.id).map((page) => pageBranch(search, page)),
    ...(rest ? listed.slice(0, MENU_FIRST) : listed).map((child) =>
      childBranch(search, place, row, child, view),
    ),
  ];
  if (held?.state === "open" && (rest > 0 || held.more))
    kids.push(
      moreBranch(
        `i:${search.id}/${row.id}/more`,
        rest,
        row.menu
          ? { kind: "menuAll", search: search.id, row: row.id }
          : { kind: "row", search: search.id, row: row.id },
        CHILD_GAP,
      ),
    );
  const count = row.menu
    ? (row.inside?.state === "open" ? row.inside.rows.length : 0) || null
    : row.known.length || null;
  const marked = isMarked(view, search, row.id);
  const asked = !action && row.id === place.asked;
  return {
    id,
    ...SIZE.section,
    port: SIZE.section.height / 2,
    gap: SECTION_GAP,
    line: held?.state === "opening" ? "reading" : held?.state === "refused" ? "refused" : "drawn",
    kids,
    make: (box) => ({
      kind: "section",
      id,
      box,
      search,
      place,
      row,
      action,
      open: listed.length > 0,
      count,
      inside: held?.state === "open" ? null : held,
      marked,
    }),
    stop: {
      id,
      activate: row.menu
        ? { kind: "menu", search: search.id, row: row.id }
        : held?.state === "refused" && held.reason === "gone"
          ? { kind: "again", search: search.id }
          : { kind: "row", search: search.id, row: row.id },
      ...(!action && (row.menu || row.opens)
        ? { fold: { search: search.id, row: row.id, menu: row.menu, open: listed.length > 0 } }
        : {}),
    },
    ...(marked ? { start: "marked" as const } : asked ? { start: "asked" as const } : {}),
  };
}

/** A comparison's place lists the rows both places have first, in one order, then its own. */
function pairedRows(search: Search, place: Place): readonly Row[] {
  if (search.kind !== "compare") return place.rows;
  const side = place.id === "0" ? "left" : "right";
  const byId = new Map(place.rows.map((row) => [row.id, row]));
  const first: Row[] = [];
  for (const pair of search.pairs) {
    const id = pair[side];
    const row = id === null ? undefined : byId.get(id);
    if (row && pair.left !== null && pair.right !== null && !first.includes(row)) first.push(row);
  }
  return [...first, ...place.rows.filter((row) => !first.includes(row))];
}

const plain = (section: { id: string; label: string }): Row => ({
  ...section,
  host: null,
  known: [],
  opens: false,
  menu: false,
  inside: null,
  opened: false,
});

function siteBranch(search: Search, place: Place, view: View): Branch {
  const id = `p:${search.id}/${place.id}`;
  const key = `${search.id}/${place.id}`;
  const failed = place.state === "failed";
  const social = failed ? [] : place.social;
  const { width, sheet, caption } = SIZE.site;
  const kids: Branch[] = search.pages
    .filter(
      (page) =>
        (page.from?.kind === "site" || page.from?.kind === "social") &&
        page.from.place === place.id,
    )
    .map((page) => pageBranch(search, page));
  if (!failed) {
    for (const row of pairedRows(search, place))
      kids.push(sectionBranch(search, place, row, false, view));
    if (place.state === "arriving") {
      const pending = `w:${key}`;
      kids.push(
        leaf({
          id: pending,
          ...SIZE.section,
          port: SIZE.section.height / 2,
          gap: SECTION_GAP,
          line: "reading",
          make: (box) => ({ kind: "pending", id: pending, box, search, place }),
        }),
      );
    }
    if (place.more.length) {
      const open = view.expanded.has(key);
      if (open)
        for (const section of place.more)
          kids.push(sectionBranch(search, place, plain(section), false, view));
      kids.push(
        moreBranch(
          `p:${key}/more`,
          open ? 0 : place.more.length,
          { kind: "more", key },
          SECTION_GAP,
        ),
      );
    }
    for (const action of place.actions)
      kids.push(sectionBranch(search, place, plain(action), true, view));
  }
  // A page opened from a row that is not drawn still grows from its site.
  const drawn = all(kids);
  for (const page of search.pages)
    if (
      page.from?.kind === "row" &&
      page.from.place === place.id &&
      !drawn.has(`o:${search.id}/${page.id}`)
    )
      kids.push(pageBranch(search, page));
  // With a picture of it a site is that picture over its name; without, one row.
  const pictured = !!place.picture && !failed;
  const body = pictured ? sheet + caption : SIZE.site.row;
  return {
    id,
    width,
    height: body + (social.length ? SIZE.site.social : 0),
    port: pictured ? sheet / 2 : SIZE.site.row / 2,
    gap: PICTURE_GAP,
    line: place.state === "arriving" ? "reading" : failed ? "refused" : "drawn",
    kids,
    align: true,
    make: (box) => ({ kind: "site", id, box, search, place, social }),
    stop: { id, activate: { kind: "site", search: search.id, place: place.id } },
    extra: (box) =>
      social.map((network, n) => ({
        id: `e:${key}/${network}`,
        rect: { x: box.x + 8 + n * 30, y: box.y + body + 6, width: 28, height: 28 },
        activate: { kind: "social", search: search.id, place: place.id, network },
      })),
  };
}

function resultBranch(search: Search, also: Also): Branch {
  const id = `a:${search.id}/${also.id}`;
  return leaf({
    id,
    ...SIZE.result,
    port: SIZE.result.height / 2,
    kids: search.pages
      .filter((page) => page.from?.kind === "result" && page.from.result === also.id)
      .map((page) => pageBranch(search, page)),
    make: (box) => ({ kind: "result", id, box, search, also }),
    stop: { id, activate: { kind: "result", search: search.id, result: also.id } },
  });
}

/** The places a search draws: never one with no name, whose results are still drawn. */
export const namedPlaces = (search: Search): readonly Place[] =>
  (search.kind === "place"
    ? [search.place]
    : search.kind === "compare"
      ? search.places
      : []
  ).filter((place) => place.title !== "");

/** A search as its tree: the request, its results page, the results, and what grew from each. */
function searchTree(search: Search, day: string, view: View): Branch {
  const kids: Branch[] = [
    ...namedPlaces(search).map((place) => siteBranch(search, place, view)),
    ...search.also.map((also) => resultBranch(search, also)),
  ];
  const drawn = all(kids);
  for (const page of search.pages)
    if (!drawn.has(`o:${search.id}/${page.id}`)) kids.push(pageBranch(search, page));
  const resultsId = `r:${search.id}`;
  const { width, sheet, caption } = SIZE.results;
  const results: Branch = {
    id: resultsId,
    width,
    height: search.results.picture ? sheet + caption : SIZE.results.row,
    port: search.results.picture ? sheet / 2 : SIZE.results.row / 2,
    gap: PICTURE_GAP,
    line: search.results.state === "reading" ? "reading" : "drawn",
    kids,
    make: (box) => ({ kind: "results", id: resultsId, box, search, results: search.results }),
    stop: { id: resultsId, activate: { kind: "results", search: search.id } },
  };
  const id = `s:${search.id}`;
  return {
    id,
    ...SIZE.request,
    port: SIZE.request.height / 2,
    gap: 0,
    line: "drawn",
    kids: [results],
    make: (box) => ({ kind: "request", id, box, search, day }),
    stop: { id, activate: { kind: "results", search: search.id } },
  };
}

type Lane = {
  nodes: HomeNode[];
  stops: Stop[];
  lines: Line[];
  parents: [string, string][];
  first: string | null;
  focus?: Box;
  head?: Box;
  reach?: Box;
};

type Parent = { id: string; stop: string | null; box: Box; port: number };

/**
 * Places a tree whose top is `top`, depth first. A parent stands at the
 * middle of its children, so a search is the centre of what grew from it;
 * where a column has no room there, the children go just under what it
 * already holds. Order down a column follows order down the one before it,
 * so no two cables cross.
 */
function placeTree(root: Branch, top: number): Lane {
  const lane: Lane = { nodes: [], stops: [], lines: [], parents: [], first: null };
  const floor = COLUMNS.map(() => -Infinity);
  const last = COLUMNS.map((): string | null => null);
  let asked: string | null = null;
  const rows: [string, string[]][] = [];
  const boxes: Box[] = [];
  const fans: { id: string; from: Point; kids: Kid[] }[] = [];
  const room = (column: number, parent: string | null) =>
    floor[column]! + (last[column] !== null && last[column] !== parent ? GROUP_GAP : 0);
  /** From the first child's top to the middle of the children, standing one under the other. */
  const middle = (kids: readonly Branch[]) => {
    let at = 0;
    let end = 0;
    kids.forEach((kid, index) => {
      end = at + kid.port;
      if (index < kids.length - 1) at += kid.height + kid.gap;
    });
    return (kids[0]!.port + end) / 2;
  };
  const visit = (branch: Branch, depth: number, want: number, parent: Parent | null): Point => {
    const column = Math.min(depth, DEEPEST);
    const deeper = Math.min(depth + 1, DEEPEST);
    const centre = branch.kids.length ? middle(branch.kids) : 0;
    let y = Math.max(want, room(column, parent?.id ?? null));
    if (branch.align && branch.kids.length && last[deeper] !== null)
      y = Math.max(y, room(deeper, branch.id) + centre - branch.port);
    y = Math.round(y);
    last[column] = parent?.id ?? null;
    const box = { x: COLUMNS[column]!, y, width: branch.width, height: branch.height };
    boxes.push(box);
    floor[column] = y + branch.height + branch.gap;
    lane.nodes.push(branch.make(box));
    if (parent) lane.parents.push([branch.id, parent.id]);
    const id = branch.stop?.id ?? null;
    if (branch.stop) lane.stops.push({ ...branch.stop, rect: box, node: branch.id, moves: {} });
    if (id && branch.start === "marked") lane.first = id;
    if (id && branch.start === "asked") asked ??= id;
    const extras = branch.extra?.(box) ?? [];
    for (const extra of extras) {
      boxes.push(extra.rect);
      lane.stops.push({ ...extra, node: branch.id, moves: {} });
    }
    let next = y + branch.port - centre;
    const kids: Kid[] = [];
    for (const kid of branch.kids) {
      const at = visit(kid, depth + 1, next, { id: branch.id, stop: id, box, port: branch.port });
      kids.push({ id: kid.id, at, state: kid.line });
      next = -Infinity;
    }
    if (kids.length)
      fans.push({ id: branch.id, from: { x: box.x + box.width, y: y + branch.port }, kids });
    if (id)
      link(
        lane.stops,
        id,
        parent?.stop ?? null,
        branch.kids.flatMap((kid) => kid.stop?.id ?? []),
      );
    if (id && extras.length) rows.push([id, extras.map((extra) => extra.id)]);
    return { x: box.x, y: y + branch.port };
  };
  visit(root, 0, 0, null);
  // Children stood above their parent's top: the whole tree comes down to start at `top`.
  const highest = Math.min(...lane.nodes.map((node) => node.box.y));
  const down = top - highest;
  for (const box of boxes) box.y += down;
  for (const { id, from, kids } of fans)
    lane.lines.push(
      ...fan(
        id,
        { x: from.x, y: from.y + down },
        kids.map((kid) => ({ ...kid, at: { x: kid.at.x, y: kid.at.y + down } })),
      ),
    );
  for (const [id, row] of rows) linkRow(lane.stops, id, row);
  lane.first ??= asked;
  return lane;
}

/** The arrows along a tree: left to the parent, right to the first child, up and down among siblings. */
function link(stops: Stop[], id: string, parent: string | null, kids: readonly string[]) {
  const byId = (key: string) => stops.find((stop) => stop.id === key);
  const self = byId(id);
  if (!self) return;
  if (parent) self.moves.left = parent;
  if (kids[0]) self.moves.right = kids[0];
  kids.forEach((kid, index) => {
    const stop = byId(kid);
    if (!stop) return;
    if (index > 0) stop.moves.up = kids[index - 1]!;
    if (index < kids.length - 1) stop.moves.down = kids[index + 1]!;
  });
}

/** A row of stops inside a node: down into it, along it, and up out of it. */
function linkRow(stops: Stop[], id: string, row: readonly string[]) {
  const byId = (key: string) => stops.find((stop) => stop.id === key);
  const self = byId(id);
  if (!self) return;
  const after = self.moves.down;
  self.moves.down = row[0]!;
  row.forEach((key, index) => {
    const stop = byId(key);
    if (!stop) return;
    stop.moves.up = id;
    if (after) stop.moves.down = after;
    if (index > 0) stop.moves.left = row[index - 1]!;
    if (index < row.length - 1) stop.moves.right = row[index + 1]!;
  });
}

const single = (node: HomeNode, stop: string, activate: Activate): Lane => ({
  nodes: [node],
  stops: [{ id: stop, rect: node.box, node: node.id, activate, moves: {} }],
  lines: [],
  parents: [],
  first: null,
});

/** Every size the agent's nodes are drawn at. */
export const AGENT = {
  // The request reaches further left than a search's words, so three lines
  // of them and where the agent is now both read whole; its edge stays the
  // trail's.
  request: { width: 264, line: 20, port: 30 },
  part: { width: 200, height: 64 },
  visit: { width: 124, sheet: 78, caption: 34 },
  reply: { width: 240, height: 112, port: 20 },
  made: { width: 240, sheet: 116, caption: 30 },
  ask: { width: 288 },
  way: { height: 60 },
} as const;
/** Lines the request's words take: fixed by its words, so nothing under them moves as it works. */
export function requestLines(text: string): number {
  const room = AGENT.request.width - 40;
  return Math.min(3, Math.max(1, Math.ceil((Array.from(text).length * 9) / room)));
}
const REQUEST_X = SIZE.request.width - AGENT.request.width;
const requestHeight = (text: string) => 6 + requestLines(text) * AGENT.request.line + 5 + 16 + 8;
const A_PART = SIZE.request.width + 32;
const A_VISIT = A_PART + AGENT.part.width + 20;
const VISIT_GAP = 12;
/** Pictures drawn along a part: the first, the second, and the newest past them. */
export const VISITS = 3;
/** How wide a request to the agent stands once it has a result, from its words to its made things. */
export const AGENT_SPAN =
  A_VISIT + VISITS * (AGENT.visit.width + VISIT_GAP) - VISIT_GAP + 36 + AGENT.made.width;
/** Parts drawn before the rest wait behind a "more". */
export const PARTS = 6;
/** Made things drawn under the reply before the rest wait behind a "more". */
export const MADE = 4;
const BAND = AGENT.visit.sheet + 6 + AGENT.visit.caption;
const BAND_GAP = 18;
const MADE_GAP = 14;
const PORT = AGENT.visit.sheet / 2;

/** The visits a part draws, at most `most`: the first ones, and the newest past them. */
export function drawnVisits(
  visits: readonly AgentVisit[],
  most: number = VISITS,
): {
  shown: AgentVisit[];
  more: number;
} {
  if (visits.length <= most) return { shown: [...visits], more: 0 };
  return {
    shown: [...visits.slice(0, most - 1), visits[visits.length - 1]!],
    more: visits.length - most,
  };
}

/** Where the result stands with `visits` pictures along each part. */
const resultAt = (visits: number) =>
  A_VISIT + visits * (AGENT.visit.width + VISIT_GAP) - VISIT_GAP + 36;
/** The head of a request beside its result: from its words to its reply. */
const headSpan = (visits: number) => resultAt(visits) + AGENT.made.width - REQUEST_X;
/**
 * How a request to the agent fits a room `room` canvas units wide: its result
 * beside its words with as many pictures along each part as leave room for
 * both, or 0 where even one does not and its result goes under its words.
 */
export function agentFit(room: number): number {
  for (let visits = VISITS; visits > 0; visits--) if (headSpan(visits) <= room) return visits;
  return 0;
}
/** The room a plan takes under a request's words before its parts are known. */
const PLAN = 3 * (BAND + BAND_GAP) - BAND_GAP;

function askHeight(ask: AgentAsk): number {
  if (!activeAsk(ask)) return 40;
  if (ask.state === "decide_elsewhere") return 184;
  if (ask.options.length) return 364;
  return ask.exact !== null ? 288 : ask.facts.length ? 212 : 152;
}

const visitLine = (visit: AgentVisit, working: boolean): LineState =>
  visit.state === "live" && working
    ? "live"
    : visit.state === "live" || visit.state === "signin"
      ? "reading"
      : visit.state === "failed"
        ? "refused"
        : "drawn";

/**
 * A request to the agent as its tree, growing down and to the right only:
 * the request stands level with its first part, each part is a band of the
 * pictures it went through, and what it found and made gathers at the right.
 * Every place is fixed by what came before it, so nothing already drawn
 * moves as a step arrives.
 */
function placeAgent(request: AgentRequest, top: number, day: string, view: View): Lane {
  const lane: Lane = { nodes: [], stops: [], lines: [], parents: [], first: null };
  const rid = request.id;
  const id = `g:${rid}`;
  const beside = view.beside ?? VISITS;
  const fit = { visits: beside || VISITS, under: beside === 0 };
  const reqBox = {
    x: REQUEST_X,
    y: top + PORT - AGENT.request.port,
    width: AGENT.request.width,
    height: requestHeight(request.text),
  };
  lane.nodes.push({ kind: "agent", id, box: reqBox, request, day });
  const stop = (node: string, box: Box, activate: Activate, at = node) => {
    const made: Stop = { id: at, rect: box, node, activate, moves: {} };
    lane.stops.push(made);
    return made;
  };
  const head = stop(id, reqBox, { kind: "detail", stop: id });
  const working = live(request.state);
  const reqPort = { x: reqBox.x + reqBox.width, y: reqBox.y + AGENT.request.port };

  let under = reqBox.y + reqBox.height + 4;
  const asks = [...request.asks].sort((a, b) => Number(activeAsk(b)) - Number(activeAsk(a)));
  let previous = head;
  for (const ask of asks) {
    const askId = `gk:${rid}/${ask.id}`;
    const height = askHeight(ask);
    const box = {
      x: reqBox.x + reqBox.width - AGENT.ask.width,
      y: under,
      width: AGENT.ask.width,
      height,
    };
    const review = !!view.reviewAsk && ask.state === "decide_elsewhere" && !!ask.elsewhere;
    lane.nodes.push({ kind: "ask", id: askId, box, request, ask, review });
    lane.parents.push([askId, id]);
    if (activeAsk(ask)) {
      const controls: { key: string; intent: HomeIntent | null }[] = [
        ...(review
          ? [{ key: "review", intent: { kind: "review" as const, request: rid, ask: ask.id } }]
          : []),
        ...answerChoices(ask).map((choice) => ({
          key: String(choice),
          intent: { kind: "answer" as const, request: rid, ask: ask.id, choice },
        })),
        { key: "read", intent: null },
      ];
      const choices = controls.map(({ key, intent }, n) =>
        stop(
          askId,
          { x: box.x + 12 + (n % 2) * 120, y: box.y + height - 40, width: 104, height: 28 },
          intent,
          `${askId}/${key}`,
        ),
      );
      const first = choices[0];
      if (first) {
        previous.moves.down = first.id;
        lane.first ??= first.id;
      }
      choices.forEach((one, n) => {
        one.moves.up = previous.id;
        const before = choices[n - 1];
        const after = choices[n + 1];
        if (before) one.moves.left = before.id;
        if (after) one.moves.right = after.id;
      });
      previous = first ?? previous;
    }
    under += height + 8;
  }
  if (wayOn(request) && !request.asks.some(activeAsk)) {
    const wayId = `gw:${rid}`;
    const box = { x: reqBox.x, y: under, width: reqBox.width, height: AGENT.way.height };
    lane.nodes.push({ kind: "way", id: wayId, box, request });
    const way = stop(wayId, box, { kind: "way", request: rid });
    way.moves.up = id;
    head.moves.down = wayId;
    under += AGENT.way.height + 8;
  }

  const all = view.expanded.has(`agent/${rid}`);
  const groups: AgentPart[] = request.visits.length
    ? [
        {
          id: "/visits",
          title: m.agent_loose_visits(),
          state: working ? "working" : "done",
          now: null,
          visits: request.visits,
          found: [],
        },
        ...request.parts,
      ]
    : request.parts;
  const parts = all ? groups : groups.slice(0, PARTS);
  const ends: { id: string; at: Point; state: LineState }[] = [];
  // Parts holding the page the agent is on now: the band travels the cable to them.
  const reading = new Set<string>();
  const partStops: Stop[] = [];
  const bandStops: Stop[][] = [];
  parts.forEach((part, n) => {
    const bandTop = top + n * (BAND + BAND_GAP);
    const pid = `gp:${rid}/${part.id}`;
    const pbox = {
      x: A_PART,
      y: bandTop + PORT - AGENT.part.height / 2,
      ...AGENT.part,
    };
    lane.nodes.push({ kind: "part", id: pid, box: pbox, request, part });
    lane.parents.push([pid, id]);
    partStops.push(stop(pid, pbox, { kind: "detail", stop: pid }));
    const { shown, more } = drawnVisits(part.visits, fit.visits);
    const kids: (Kid & { width: number })[] = [];
    const stops: Stop[] = [];
    let previous = pid;
    shown.forEach((visit, k) => {
      const vid = `gv:${rid}/${visit.id}`;
      const box = {
        x: A_VISIT + k * (AGENT.visit.width + VISIT_GAP),
        y: bandTop,
        width: AGENT.visit.width,
        height: BAND,
      };
      const found = part.found.find((one) => one.visit === visit.id) ?? null;
      lane.nodes.push({
        kind: "visit",
        id: vid,
        box,
        request,
        visit,
        found,
        more: k === shown.length - 1 ? more : 0,
      });
      lane.parents.push([vid, previous]);
      previous = vid;
      stops.push(stop(vid, box, { kind: "visit", request: rid, visit: visit.id }));
      kids.push({
        id: vid,
        at: { x: box.x, y: bandTop + PORT },
        state: visitLine(visit, working && request.state !== "waiting"),
        width: box.width,
      });
    });
    bandStops.push(stops);
    const runs = row(pid, { x: pbox.x + pbox.width, y: bandTop + PORT }, kids);
    const now = kids.find((kid) => kid.state === "live");
    if (now) {
      reading.add(pid);
      const into = runs.find((run) => run.to === now.id)!;
      into.band = {
        d: `M ${pbox.x + pbox.width},${bandTop + PORT} L ${now.at.x},${bandTop + PORT}`,
        phase: "on",
      };
    }
    lane.lines.push(...runs);
    const last = kids[kids.length - 1];
    ends.push({
      id: last?.id ?? pid,
      at: last
        ? { x: last.at.x + last.width, y: bandTop + PORT }
        : { x: pbox.x + pbox.width, y: bandTop + PORT },
      state: part.state === "failed" || part.state === "stopped" ? "refused" : "drawn",
    });
  });
  lane.lines.push(
    ...fan(
      id,
      reqPort,
      parts.map((part, n) => ({
        id: `gp:${rid}/${part.id}`,
        at: { x: A_PART, y: top + n * (BAND + BAND_GAP) + PORT },
        state: "drawn" as const,
      })),
    ).map((line) =>
      reading.has(line.to) ? { ...line, band: { d: line.d, phase: "in" as const } } : line,
    ),
  );
  const rest = groups.length - PARTS;
  if (rest > 0) {
    const mid = `gp:${rid}/more`;
    const foot = top + parts.length * (BAND + BAND_GAP) - BAND_GAP;
    const box = { x: A_PART, y: foot + 10, ...SIZE.more };
    lane.nodes.push({ kind: "more", id: mid, box, count: all ? 0 : rest });
    const more = stop(mid, box, { kind: "more", key: `agent/${rid}` });
    const last = partStops[partStops.length - 1];
    if (last) {
      last.moves.down = mid;
      more.moves.up = last.id;
    }
    more.moves.left = id;
  }

  // What it found and made gathers at the right, or under its words where the
  // room is narrow: the reply at the head, the made things under it.
  const result: Stop[] = [];
  const resultX = fit.under ? reqBox.x + reqBox.width - AGENT.reply.width : resultAt(fit.visits);
  const rbox = {
    x: resultX,
    y: fit.under ? under + 8 : top + PORT - AGENT.reply.port,
    ...AGENT.reply,
    height:
      AGENT.reply.height +
      (request.reply?.points.length ?? 0) * 38 +
      (request.reply?.figures.length ?? 0) * 54,
  };
  const replyHead = { ...rbox, height: AGENT.reply.height };
  lane.head =
    fit.under && (request.asks.some(activeAsk) || (!request.reply && !request.made.length))
      ? reqBox
      : bounds([reqBox, replyHead])!;
  lane.reach = bounds([lane.head, { x: reqBox.x, y: top, width: 1, height: PLAN }])!;
  if (request.reply || request.made.length) {
    const replyId = `gr:${rid}`;
    const target = {
      id: replyId,
      at: { x: rbox.x, y: rbox.y + AGENT.reply.port },
      state: "drawn" as const,
    };
    if (request.reply || working)
      lane.nodes.push({ kind: "reply", id: replyId, box: rbox, request });
    if (request.reply) result.push(stop(replyId, rbox, { kind: "reply", request: rid }));
    lane.parents.push([replyId, id]);
    const showAll = view.expanded.has(`made/${rid}`);
    const made = showAll ? request.made : request.made.slice(0, MADE);
    let y = rbox.y + rbox.height + 16;
    const faces: Kid[] = [];
    for (const thing of made) {
      const mid = `gm:${rid}/${thing.id}`;
      const box = {
        x: resultX,
        y,
        width: AGENT.made.width,
        height: AGENT.made.sheet + 6 + AGENT.made.caption,
      };
      lane.nodes.push({ kind: "made", id: mid, box, request, made: thing });
      lane.parents.push([mid, replyId]);
      result.push(stop(mid, box, { kind: "made", request: rid, made: thing.id }));
      faces.push({ id: mid, at: { x: box.x, y: y + AGENT.made.sheet / 2 }, state: "drawn" });
      y += box.height + MADE_GAP;
    }
    const hidden = request.made.length - MADE;
    if (hidden > 0) {
      const mid = `gm:${rid}/more`;
      const box = { x: resultX, y, ...SIZE.more };
      lane.nodes.push({ kind: "more", id: mid, box, count: showAll ? 0 : hidden });
      result.push(stop(mid, box, { kind: "more", key: `made/${rid}` }));
    }
    lane.lines.push(...gather(target, working || fit.under ? [] : ends, faces));
    const results = new Set([replyId, ...result.map((one) => one.node)]);
    if (!working)
      lane.focus = bounds(
        lane.nodes.filter((node) => results.has(node.id)).map((node) => node.box),
      )!;
  }

  // The keyboard goes along the tree: right into the parts, along a band, and on to the result.
  if (partStops[0]) head.moves.right = partStops[0].id;
  partStops.forEach((part, n) => {
    part.moves.left = id;
    if (n > 0) part.moves.up = partStops[n - 1]!.id;
    if (n < partStops.length - 1) part.moves.down = partStops[n + 1]!.id;
    const band = bandStops[n]!;
    if (band[0]) part.moves.right = band[0].id;
    else if (result[0]) part.moves.right = result[0].id;
    band.forEach((visit, k) => {
      visit.moves.left = k > 0 ? band[k - 1]!.id : part.id;
      if (k < band.length - 1) visit.moves.right = band[k + 1]!.id;
      else if (result[0]) visit.moves.right = result[0].id;
      const above = bandStops[n - 1];
      const below = bandStops[n + 1];
      if (above?.length) visit.moves.up = above[Math.min(k, above.length - 1)]!.id;
      if (below?.length) visit.moves.down = below[Math.min(k, below.length - 1)]!.id;
    });
  });
  result.forEach((one, n) => {
    one.moves.left = partStops[0]?.id ?? id;
    if (n > 0) one.moves.up = result[n - 1]!.id;
    if (n < result.length - 1) one.moves.down = result[n + 1]!.id;
  });
  if (!working && !lane.first && result[0]) lane.first = result[0].id;
  return lane;
}

function laidAgent(entry: AgentEntry, top: number, day: string, view: View): Lane {
  const request = entry.request;
  if (!view.open.includes(entry.id)) {
    const node: HomeNode = {
      kind: "agentFolded",
      id: `gc:${request.id}`,
      // Its trail says how it ended in words, and wants the room to say it.
      box: { x: 0, y: top, width: SIZE.folded.width + 160, height: SIZE.folded.height },
      request,
      day,
    };
    return single(node, `g:${request.id}`, { kind: "open", search: entry.id });
  }
  return placeAgent(request, top, day, view);
}

/** One search is open at a time, as its tree; every other is one line of the trail. */
const isFolded = (entry: DeskEntry, view: View) =>
  entry.kind === "address" || !view.open.includes(entry.id);

function mapActivate(search: string, piece: MapPiece): Activate {
  if (piece.kind === "destination")
    return { kind: "destination", search, id: piece.destination.id };
  if (piece.kind === "more")
    return { kind: "mapCard", search, id: piece.parent.slice(piece.parent.indexOf("/") + 1) };
  const target = piece.sub.target;
  return target.kind === "row"
    ? { kind: "row", search, row: target.row }
    : { kind: "sub", search, id: target.id, sub: target.sub };
}

/** A search drawn as its map: one node holding the whole drawing, and a stop for each place on it. */
function mapLane(search: MapSearch, top: number, day: string, view: View): Lane {
  if (isFolded(search, view)) {
    const node: HomeNode = {
      kind: "chip",
      id: `c:${search.id}`,
      box: { x: 0, y: top, ...SIZE.folded },
      search,
      day,
    };
    return single(node, `s:${search.id}`, { kind: "unfold", search: search.id });
  }
  if (!view.map) return { nodes: [], stops: [], lines: [], parents: [], first: null };
  const { laid, keys } = view.map.lay(search);
  const id = `m:${search.id}`;
  const box = { x: 0, y: top, width: laid.width, height: laid.height };
  const at = (rect: Box): Box => ({ ...rect, y: rect.y + top });
  const moves = (stop: string): Stop["moves"] => {
    const { up, down, left, right } = keys.get(stop) ?? {};
    return {
      ...(up ? { up } : {}),
      ...(down ? { down } : {}),
      ...(left ? { left } : {}),
      ...(right ? { right } : {}),
    };
  };
  const stops: Stop[] = [
    {
      id: laid.head,
      rect: at(laid.root),
      node: id,
      activate: { kind: "results", search: search.id },
      moves: moves(laid.head),
    },
    ...laid.pieces.map((piece) => ({
      id: piece.stop,
      rect: at(piece.box),
      node: id,
      activate: mapActivate(search.id, piece),
      moves: moves(piece.stop),
    })),
  ];
  const marked =
    view.marked?.search === search.id
      ? laid.pieces.find(
          (piece) =>
            (piece.kind === "destination" && piece.destination.id === view.marked!.entry) ||
            (piece.kind === "sub" &&
              (piece.sub.target.kind === "row"
                ? piece.sub.target.row
                : `${piece.sub.target.id}-${piece.sub.target.sub}`) === view.marked!.entry),
        )
      : undefined;
  return {
    nodes: [{ kind: "map", id, box, search, laid }],
    stops,
    lines: [],
    parents: [],
    first: marked?.stop ?? null,
    head: at(laid.root),
    reach: box,
  };
}

function laidEntry(entry: DeskEntry, top: number, day: string, view: View): Lane {
  if (entry.kind === "agent") return laidAgent(entry, top, day, view);
  if (entry.kind === "map") return mapLane(entry, top, day, view);
  if (entry.kind === "address") {
    const id = `t:${entry.id}`;
    return single({ kind: "address", id, box: { x: 0, y: top, ...SIZE.address }, entry }, id, {
      kind: "address",
      entry: entry.id,
    });
  }
  if (isFolded(entry, view))
    return single(
      {
        kind: "folded",
        id: `c:${entry.id}`,
        box: { x: 0, y: top, ...SIZE.folded },
        search: entry,
        day,
      },
      `s:${entry.id}`,
      { kind: "open", search: entry.id },
    );
  return placeTree(searchTree(entry, day, view), top);
}

function laidElement(element: DeskElement, view: View): Lane {
  const id = `el:${element.element}`;
  const size = ELEMENT[element.kind];
  const drawn = view.drawnHeight?.(element.element);
  const height =
    drawn && Number.isFinite(drawn)
      ? Math.min(ELEMENT_HEIGHT_LIMIT, Math.max(ELEMENT_HEAD, Math.ceil(drawn)))
      : size.height;
  const box = { x: 0, y: 0, width: size.width, height };
  const head = { ...box, height: ELEMENT_HEAD };
  return {
    nodes: [{ kind: "element", id, box, element }],
    stops: [
      {
        id: `e:${element.element}`,
        rect: head,
        node: id,
        activate: { kind: "edit", element: element.element },
        moves: {},
      },
    ],
    lines: [],
    parents: [],
    first: null,
    head,
  };
}

/**
 * The desk from its model: the newest at the top, under the field it was
 * asked in, and everything earlier below it as a trail, each earlier day
 * under its mark. The same model and view always give the same canvas.
 */
export function layout(days: readonly DeskDay[], today: string, view: View): Laid {
  const nodes: HomeNode[] = [];
  const stops: Stop[] = [];
  const parents = new Map<string, string>();
  const lanes: Record<string, LaidLane> = Object.create(null) as Record<string, LaidLane>;
  const roots: string[] = [];
  let first: string | null = null;
  let bottom: number | null = null;
  let after: "day" | "folded" | "lane" = "lane";
  // Folded searches stand in a column under the one in front, as far as the room goes.
  let front: number | null = null;
  let lastFolded: string | null = null;
  let hiding = 0;
  let overflowed = false;
  const stackOpen = view.expanded.has(FOLDED_STACK);

  const item = (key: string, lane: Lane, folded: boolean, thing: DeskThing | undefined) => {
    const head = lane.nodes[0]!;
    const box = bounds(lane.nodes.map((node) => node.box))!;
    const placement = thing && view.placement?.(thing);
    const offset = placement && { x: placement.x - head.box.x, y: placement.y - head.box.y };
    return { key, lane, head, box, thing, placement, offset, folded };
  };
  const own = (view.elements ?? []).map((element) =>
    item(`e:${element.element}`, laidElement(element, view), false, {
      element: element.element,
    }),
  );
  const groups = days.map((day) =>
    day.entries.flatMap((entry) => {
      const thing: DeskThing | undefined =
        entry.kind === "agent"
          ? { request: entry.request.id }
          : entry.kind === "address"
            ? entry.page
              ? { page: entry.page }
              : undefined
            : { search: entry.id };
      const lane = laidEntry(entry, 0, day.key, view);
      // A map waits for its host before it takes any room.
      return lane.nodes.length ? [item(entry.id, lane, isFolded(entry, view), thing)] : [];
    }),
  );
  const placed = [own, ...groups].flatMap((items) =>
    items.flatMap(({ box, offset }) => (offset ? [moved(box, offset)] : [])),
  );
  const freeY = (box: Box) => {
    let y = box.y;
    for (const obstacle of placed) {
      if (!overlaps({ ...box, y }, obstacle)) continue;
      y = snap(obstacle.y + obstacle.height + LANE_GAP);
    }
    return y;
  };
  placed.sort((a, b) => a.y - b.y);
  // How many folded searches run on from each one, down the column.
  const runFrom = new Map<(typeof own)[number], number>();
  const flat = [...own, ...groups.flat()];
  for (let index = flat.length - 1, count = 0; index >= 0; index--) {
    const one = flat[index]!;
    if (!one.offset) count = one.folded ? count + 1 : 0;
    runFrom.set(one, count);
  }
  const stackMore = (key: string, count: number) => {
    const lane = lanes[key]!;
    const id = `stack:${key}`;
    const box = {
      x: lane.box.x,
      y: lane.box.y + lane.box.height + FOLDED_GAP * 2,
      ...SIZE.more,
    };
    nodes.push({ kind: "more", id, box, count });
    stops.push({
      id,
      rect: box,
      node: id,
      moves: {},
      activate: { kind: "more", key: FOLDED_STACK },
    });
    lanes[key] = {
      ...lane,
      box: bounds([lane.box, box])!,
      reach: bounds([lane.reach, box])!,
      nodes: [...lane.nodes, id],
    };
    bottom = box.y + box.height;
  };

  /** A folded search that would pass the foot of the room seen with the one in front. */
  const overflows = (one: (typeof own)[number]) => {
    if (!one.folded || one.offset || !view.stackRoom || front === null || lastFolded === null)
      return false;
    const top = snap((bottom ?? 0) + (after === "lane" ? LANE_GAP : FOLDED_GAP));
    return top + one.box.height + FOLDED_GAP * 2 + SIZE.more.height > front + view.stackRoom;
  };
  const collapse = (one: (typeof own)[number]) => {
    hiding = runFrom.get(one) ?? 1;
    stackMore(lastFolded!, hiding);
  };

  const lay = (one: (typeof own)[number]) => {
    const stacked = one.folded && !one.offset;
    if (stacked && hiding === 0 && overflows(one)) {
      if (stackOpen) overflowed = true;
      else collapse(one);
    }
    if (stacked && hiding > 0) {
      hiding--;
      return;
    }
    layLane(one);
    if (!stacked) return;
    lastFolded = one.key;
    if (overflowed && (runFrom.get(one) ?? 1) === 1) {
      overflowed = false;
      stackMore(one.key, 0);
    }
  };

  const layLane = ({
    key,
    lane,
    head,
    box,
    thing,
    placement,
    offset,
    folded,
  }: (typeof own)[number]) => {
    const gap = after === "day" ? AFTER_DAY : folded && after === "folded" ? FOLDED_GAP : LANE_GAP;
    const top: number = bottom === null ? 0 : snap(bottom + gap);
    const delta = offset ?? { x: 0, y: freeY({ ...box, y: box.y + top }) - box.y };
    const extent = moved(box, delta);
    const words = moved(lane.head ?? head.box, delta);
    const lineId = `l:${key}`;
    if (lane.lines.length)
      nodes.push({
        kind: "lines",
        id: lineId,
        box: extent,
        lines: lane.lines.map((line) => ({
          ...line,
          d: shift(line.d, box),
          ...(line.band ? { band: { ...line.band, d: shift(line.band.d, box) } } : {}),
        })),
      });
    nodes.push(...lane.nodes.map((node) => ({ ...node, box: moved(node.box, delta) })));
    stops.push(...lane.stops.map((stop) => ({ ...stop, rect: moved(stop.rect, delta) })));
    for (const [child, parent] of lane.parents) parents.set(child, parent);
    if (lane.stops[0]) roots.push(lane.stops[0].id);
    const start = lane.first ?? lane.stops[0]?.id ?? null;
    lanes[key] = {
      box: extent,
      top: delta.y,
      head: words,
      reach: bounds([extent, lane.reach ? moved(lane.reach, delta) : words])!,
      nodes: [...(lane.lines.length ? [lineId] : []), ...lane.nodes.map((node) => node.id)],
      first: start,
      ...(lane.focus ? { focus: moved(lane.focus, delta) } : {}),
      ...(thing ? { thing, root: head.id } : {}),
      ...(placement ? { placement } : {}),
    };
    if (key === view.lead) first = start;
    if (!offset) {
      bottom = extent.y + extent.height;
      after = folded ? "folded" : "lane";
      if (!folded || front === null) front = extent.y;
      if (!folded) lastFolded = null;
    }
  };
  own.forEach(lay);
  days.forEach((day, index) => {
    const items = groups[index]!;
    if (!items.length) return;
    if (hiding === 0 && !stackOpen && overflows(items[0]!)) collapse(items[0]!);
    const gone = hiding >= items.length && items.every((one) => one.folded && !one.offset);
    if (day.key !== today && !gone) {
      const y: number = bottom === null ? 0 : snap(bottom + DAY_GAP);
      const x = AXIS - SIZE.day.width / 2;
      const box = { x, y, ...SIZE.day };
      box.y = freeY(box);
      nodes.push({ kind: "day", id: `d:${day.key}`, box, day, today });
      bottom = box.y + box.height;
      after = "day";
    }
    items.forEach(lay);
  });
  // Up and down from a request go to the requests before and after it.
  const byId = new Map(stops.map((stop) => [stop.id, stop]));
  roots.forEach((id, index) => {
    const stop = byId.get(id)!;
    if (index > 0) stop.moves.up ??= roots[index - 1]!;
    if (index < roots.length - 1) stop.moves.down ??= roots[index + 1]!;
    // A folded map's chip goes on along the trail sideways too.
    if (stop.activate?.kind === "unfold") {
      if (index > 0) stop.moves.left ??= roots[index - 1]!;
      if (index < roots.length - 1) stop.moves.right ??= roots[index + 1]!;
    }
  });
  // With no lead, the newest is in front.
  if (!view.lead || !lanes[view.lead]) first = Object.values(lanes)[0]?.first ?? null;
  first ??= stops[0]?.id ?? null;
  return {
    nodes,
    stops,
    first,
    lanes,
    parents,
    height: Math.max(bottom ?? 0, ...placed.map((box) => box.y + box.height)),
  };
}

export const flowRoot = (lane: LaidLane) => lane.thing && deskThingKey(lane.thing);

export function moved<T extends Point>(point: T, delta: Point): T {
  return { ...point, x: point.x + delta.x, y: point.y + delta.y };
}

/** A path moved so that `origin` is its zero. */
function shift(d: string, origin: Point): string {
  let axis = 0;
  return d.replace(/-?\d+(?:\.\d+)?/gu, (value) => {
    const moved = Number(value) - (axis++ % 2 === 0 ? origin.x : origin.y);
    return String(Math.round(moved * 100) / 100);
  });
}
