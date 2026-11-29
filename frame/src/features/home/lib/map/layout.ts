import type { Destination, MapSearch } from "$domain/home";
import { LEAD_SUBS, MAP, PITCH } from "./size";
import { stations } from "./stations";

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
      lead: boolean;
      /** It has subpages to show beside its station. */
      expandable: boolean;
      expanded: boolean;
    }
  | { kind: "sub"; stop: string; box: Box; parent: string; sub: SubItem }
  | { kind: "more"; stop: string; box: Box; parent: string; count: number };

type ColumnKind = "lead" | "leadSubs" | "station" | "subs";

/** A column of stops, top to bottom: a station of destinations or a column of subpages. */
export type Column = {
  id: string;
  kind: ColumnKind;
  box: Box;
  stops: string[];
  /** What the column is called to a screen reader: by caption, or by the ranks it holds. */
  name:
    | { kind: "videos" | "discussions" }
    | { kind: "results"; from: number; to: number }
    | { kind: "subpages"; of: string };
  caption: "videos" | "discussions" | null;
  /** The stop each subpage grows from. */
  parent?: string;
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
  columns: readonly Column[];
  /** One path per station: its spine and ticks; the trunk first. */
  paths: readonly { id: string; d: string }[];
  /** The trunk's first stretch, drawn while the results are still being read. */
  stub: Box | null;
};

export type MapBirth = { rows: number };

const R = 8;
const round = (value: number) => Math.round(value * 100) / 100;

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
  return parts.join("").replace(/-?\d+\.\d+/gu, (value) => String(round(Number(value))));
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

/**
 * A map from its search: the root at the left on the trunk, the lead and its
 * subpages next, then stations of destinations in relevance order. Every slot
 * is fixed by the rows chosen at birth and the destinations ranked before it,
 * so a later destination only ever joins the end. Subpages the person expands
 * open a column beside their station and push later stations right.
 */
export function mapLayout(
  search: MapSearch,
  birth: MapBirth,
  expanded: ReadonlySet<string>,
): MapLaid {
  const id = search.id;
  const head = `s:${id}`;
  const rootHeight = search.state === "failed" ? MAP.root.failed : MAP.root.minHeight;
  const lead = search.destinations.find((one) => one.id === search.lead) ?? null;
  const rest = search.destinations.filter((one) => one !== lead);
  const pieces: MapPiece[] = [];
  const columns: Column[] = [];
  const paths: { id: string; d: string }[] = [];
  const gridOf = (rows: number) => rows * MAP.node.height + (rows - 1) * MAP.rowGap;
  if (!search.destinations.length) {
    const reading = search.state === "reading";
    // While the results are read the root already stands where the trunk will
    // run once the rows are born, so nothing moves when they arrive.
    const band = reading && birth.rows > 0 ? Math.max(gridOf(birth.rows), rootHeight) : 0;
    const trunk = band ? MAP.caption + band / 2 : rootHeight / 2;
    const root = { x: 0, y: trunk - rootHeight / 2, width: MAP.root.width, height: rootHeight };
    return {
      width: MAP.root.width + (reading ? MAP.stub : 0),
      height: band ? MAP.caption + band : rootHeight,
      trunk,
      root,
      head,
      pieces,
      columns,
      paths,
      stub: reading ? { x: MAP.root.width, y: trunk, width: MAP.stub, height: 0 } : null,
    };
  }
  const rows = Math.max(1, birth.rows);
  const grid = gridOf(rows);
  const band = Math.max(grid, lead ? MAP.lead.height : 0, rootHeight);
  const trunk = MAP.caption + band / 2;
  const gridTop = trunk - grid / 2;
  const root = { x: 0, y: trunk - rootHeight / 2, width: MAP.root.width, height: rootHeight };
  let x = MAP.root.width + MAP.stationGap;
  let rank = 0;

  const subColumn = (
    columnId: string,
    kind: "leadSubs" | "subs",
    spineX: number,
    groups: { parent: Destination; top: number; level: number; subs: SubItem[]; more: number }[],
  ) => {
    const stops: string[] = [];
    let floor = -Infinity;
    let d = "";
    for (const group of groups) {
      const parentStop = stopOf(id, group.parent.id);
      const count = group.subs.length + (group.more ? 1 : 0);
      const height = count * MAP.sub.height + (count - 1) * MAP.subGap;
      let y = kind === "leadSubs" ? group.level - height / 2 : group.top;
      y = Math.max(y, floor);
      const centres: number[] = [];
      const nodeX = spineX + MAP.spine;
      group.subs.forEach((sub, n) => {
        const box = { x: nodeX, y: y + n * (MAP.sub.height + MAP.subGap), ...MAP.sub };
        const stop = subStopOf(id, group.parent.id, sub.id);
        pieces.push({ kind: "sub", stop, box, parent: parentStop, sub });
        stops.push(stop);
        centres.push(box.y + MAP.sub.height / 2);
      });
      if (group.more) {
        const box = {
          x: nodeX,
          y: y + group.subs.length * (MAP.sub.height + MAP.subGap),
          ...MAP.sub,
        };
        const stop = subStopOf(id, group.parent.id, "more");
        pieces.push({ kind: "more", stop, box, parent: parentStop, count: group.more });
        stops.push(stop);
        centres.push(box.y + MAP.sub.height / 2);
      }
      if (kind === "subs") d += `M${spineX - MAP.stationGap} ${group.level}H${spineX}`;
      d += spine(spineX, group.level, centres, nodeX);
      floor = y + height + MAP.rowGap;
      const column: Column = {
        id: `${columnId}/${group.parent.id}`,
        kind,
        box: { x: spineX, y, width: MAP.spine + MAP.sub.width, height },
        stops: stops.splice(0),
        name: { kind: "subpages", of: group.parent.title },
        caption: null,
        parent: parentStop,
      };
      columns.push(column);
    }
    if (d) paths.push({ id: columnId, d });
  };

  if (lead) {
    const box = { x: x + MAP.spine, y: trunk - MAP.lead.height / 2, ...pick(MAP.lead) };
    const subs = subsOf(search, lead);
    const stop = stopOf(id, lead.id);
    pieces.push({
      kind: "destination",
      stop,
      box,
      destination: lead,
      lead: true,
      expandable: false,
      expanded: subs.length > 0,
    });
    columns.push({
      id: `lead`,
      kind: "lead",
      box: { x, y: box.y, width: MAP.spine + MAP.lead.width, height: MAP.lead.height },
      stops: [stop],
      name: { kind: "results", from: 1, to: 1 },
      caption: null,
    });
    paths.push({ id: "lead", d: spine(x, trunk, [trunk], box.x) });
    rank = 1;
    x += PITCH.lead;
    const shown = subs.slice(0, LEAD_SUBS);
    if (shown.length)
      subColumn("leadSubs", "leadSubs", x, [
        { parent: lead, top: trunk, level: trunk, subs: shown, more: subs.length - shown.length },
      ]);
    x += PITCH.sub;
  }

  for (const [n, station] of stations(rest, rows).entries()) {
    const stops: string[] = [];
    const centres: number[] = [];
    const nodeX = x + MAP.spine;
    const opened: { parent: Destination; top: number; level: number; subs: SubItem[] }[] = [];
    for (const [row, member] of station.members.entries()) {
      const destination = rest.find((one) => one.id === member)!;
      const box = {
        x: nodeX,
        y: gridTop + row * (MAP.node.height + MAP.rowGap),
        ...pick(MAP.node),
      };
      const stop = stopOf(id, member);
      const subs = subsOf(search, destination);
      const open = subs.length > 0 && expanded.has(`${id}/${member}`);
      pieces.push({
        kind: "destination",
        stop,
        box,
        destination,
        lead: false,
        expandable: subs.length > 0,
        expanded: open,
      });
      stops.push(stop);
      centres.push(box.y + MAP.node.height / 2);
      if (open)
        opened.push({ parent: destination, top: box.y, level: box.y + MAP.node.height / 2, subs });
    }
    columns.push({
      id: `station-${n}`,
      kind: "station",
      box: { x, y: gridTop, width: MAP.spine + MAP.node.width, height: grid },
      stops,
      name:
        station.kind === "general"
          ? { kind: "results", from: rank + 1, to: rank + station.members.length }
          : { kind: station.kind === "video" ? "videos" : "discussions" },
      caption: station.caption ? (station.kind === "video" ? "videos" : "discussions") : null,
    });
    rank += station.members.length;
    paths.push({ id: `station-${n}`, d: spine(x, trunk, centres, nodeX) });
    x += PITCH.node;
    if (opened.length) {
      subColumn(
        `subs-${n}`,
        "subs",
        x,
        opened.map((group) => ({ ...group, more: 0 })),
      );
      x += PITCH.sub;
    }
  }
  const lastSpine = Math.max(
    ...columns.filter((one) => one.kind !== "subs").map((one) => one.box.x),
  );
  paths.unshift({ id: "trunk", d: `M${MAP.root.width} ${trunk}H${lastSpine}` });
  const extent = pieces.reduce<{ right: number; bottom: number }>(
    (most, piece) => ({
      right: Math.max(most.right, piece.box.x + piece.box.width),
      bottom: Math.max(most.bottom, piece.box.y + piece.box.height),
    }),
    { right: root.width, bottom: Math.max(root.y + root.height, gridTop + grid) },
  );
  return {
    width: Math.ceil(extent.right),
    height: Math.ceil(extent.bottom),
    trunk,
    root,
    head,
    pieces,
    columns,
    paths,
    stub: null,
  };
}

const pick = (size: { width: number; height: number }) => ({
  width: size.width,
  height: size.height,
});
