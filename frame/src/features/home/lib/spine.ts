import {
  anchorBelow,
  bounds,
  FLOW,
  stackColumn,
  stackSheet,
  type Point,
  type Rect,
} from "$shared/canvas";
import type { DeskPlacement, DeskThing } from "$domain/desks";
import type { Entry, ThreadView } from "$domain/home";
import { fan } from "./fan";
import {
  laidElement,
  laidEntry,
  moved,
  shift,
  SIZE,
  type Box,
  type DeskDay,
  type HomeNode,
  type Laid,
  type LaidLane,
  type Lane,
  type Stop,
  type View,
} from "./layout";

/** An agent request, as its stack's key names it. */
export const AGENT_RUN = "agent:";

/** One moment of a thread, as a stack shows it. */
type Moment = ThreadView["moments"][number];

export type SpineView = View & {
  /** The desk's threads, oldest first: every moment of every one is a run of the desk. */
  threads: readonly ThreadView[];
  /** The run drawn open: a search's id or an agent request's key; null in the overview. */
  run: string | null;
  /** Every other run and typed address, newest first: the column's order from the top. */
  folded: readonly string[];
  /** Every run stands as its stack, laid out as a sheet. */
  overview: boolean;
  /** In the overview, the run that stood open: its stack is marked. */
  current?: string | null;
  /** The desk's agent requests, by key, as their stacks show them. */
  agents?: ReadonlyMap<string, ThreadView>;
  /** The room the open agent request takes, once its work has drawn it. */
  agentSize?: { width: number; height: number } | null;
  /** Moments the person moved by hand: automatic layout never moves them. */
  pinned?: (thing: DeskThing) => DeskPlacement | undefined;
  /** What else of the person's stands on the desk: the open run keeps clear of it. */
  around?: readonly Box[];
};

export type SpineLaid = Laid & {
  /** Where the open run starts, wherever it is drawn. */
  anchor: Point;
};

export const trailStop = (key: string) => `tr:${key}`;

/** Before an agent request has measured itself, the room it is given. */
const AGENT_ROOM = { width: 960, height: 480 } as const;

/** A run on its own as a stack shows it: one moment, its own thread. */
const single = (key: string, moment: Moment): ThreadView => ({
  id: key,
  title: moment.query,
  created: moment.at,
  updated: moment.at,
  moments: [moment],
});

/**
 * The desk: one run open, read from its start, and every other run folded
 * into a stack of the same size in one column at its left, the newest at the
 * top, a line from that stack into the open run. The person's own things
 * stay where they put them; the open run starts clear below any it would cover.
 */
export function spine(days: readonly DeskDay[], view: SpineView): SpineLaid {
  const nodes: HomeNode[] = [];
  const stops: Stop[] = [];
  const parents = new Map<string, string>();
  const lanes: Record<string, LaidLane> = Object.create(null) as Record<string, LaidLane>;
  const held = new Map<string, { entry: Entry; day: string }>();
  for (const day of days)
    for (const entry of day.entries) held.set(entry.id, { entry, day: day.key });
  const moments = new Map<string, Moment>();
  for (const thread of view.threads)
    for (const moment of thread.moments) if (held.has(moment.id)) moments.set(moment.id, moment);
  const taken: Box[] = [];

  function put(key: string, lane: Lane, delta: Point, extra: Partial<LaidLane> = {}) {
    const box = bounds(lane.nodes.map((node) => node.box))!;
    const extent = moved(box, delta);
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
    const head = moved(lane.head ?? lane.nodes[0]!.box, delta);
    lanes[key] = {
      box: extent,
      top: extent.y,
      head,
      reach: bounds([extent, lane.reach ? moved(lane.reach, delta) : head])!,
      nodes: [...(lane.lines.length ? [lineId] : []), ...lane.nodes.map((node) => node.id)],
      first: lane.first ?? lane.stops[0]?.id ?? null,
      ...extra,
    };
    return lanes[key];
  }

  // The person's own things stay where they put them; one not placed yet waits left of the column.
  const loose: { element: string; lane: Lane }[] = [];
  for (const element of view.elements ?? []) {
    const lane = laidElement(element, view);
    const thing = { element: element.element };
    const placement = view.placement?.(thing);
    if (!placement) {
      loose.push({ element: element.element, lane });
      continue;
    }
    const head = lane.nodes[0]!.box;
    const laid = put(
      `e:${element.element}`,
      lane,
      { x: placement.x - head.x, y: placement.y - head.y },
      { thing, root: lane.nodes[0]!.id, placement },
    );
    taken.push(laid.box);
  }
  const obstacles = [...taken, ...(view.around ?? [])];

  // The open run, from the anchor: a search laid here, an agent request drawn here by its work.
  let anchor: Point = { x: 0, y: 0 };
  let level = FLOW.stack.height / 2;
  let root: string | null = null;
  let openBox: Rect | null = null;
  const search = !view.overview && view.run ? held.get(view.run) : undefined;
  if (search && search.entry.kind !== "address") {
    const shown = { ...view, open: [...view.open, search.entry.id] };
    const lane = laidEntry(search.entry, 0, search.day, shown);
    if (lane.nodes.length) {
      const box = bounds(lane.nodes.map((node) => node.box))!;
      const head = lane.head ?? lane.nodes[0]!.box;
      const thing = { search: search.entry.id };
      const pinned = view.pinned?.(thing);
      anchor = pinned
        ? {
            x: pinned.x - (lane.nodes[0]!.box.x - box.x),
            y: pinned.y - (lane.nodes[0]!.box.y - box.y),
          }
        : anchorBelow(box, obstacles);
      const delta = { x: anchor.x - box.x, y: anchor.y - box.y };
      const laid = put(search.entry.id, lane, delta, {
        thing,
        root: lane.nodes[0]!.id,
        ...(pinned ? { placement: pinned } : {}),
      });
      level = head.y + delta.y + head.height / 2;
      openBox = laid.box;
      root = lane.stops[0]?.id ?? null;
    }
  } else if (!view.overview && view.run?.startsWith(AGENT_RUN)) {
    const size = view.agentSize ?? AGENT_ROOM;
    anchor = anchorBelow(size, obstacles);
    level = anchor.y + FLOW.stack.height / 2;
    openBox = { ...anchor, ...size };
  }

  // Every other run folds to its stack: a column at the open run's left, or the overview's sheet.
  const keys = view.folded.filter((key) => key !== view.run);
  const order = view.overview ? [...keys].reverse() : keys;
  const places = view.overview ? stackSheet(order) : stackColumn(keys, anchor, level);
  const cards: string[] = [];
  for (const key of order) {
    const box = places.get(key)!;
    const entry = held.get(key)?.entry;
    if (entry?.kind === "address") {
      const id = `t:${entry.id}`;
      const at = { ...box, ...SIZE.address, y: box.y + (box.height - SIZE.address.height) / 2 };
      put(
        entry.id,
        {
          nodes: [{ kind: "address", id, box: at, entry }],
          stops: [
            { id, rect: at, node: id, activate: { kind: "address", entry: entry.id }, moves: {} },
          ],
          lines: [],
          parents: [],
          first: null,
        },
        { x: 0, y: 0 },
        entry.page ? { thing: { page: entry.page }, root: id } : {},
      );
      cards.push(id);
      continue;
    }
    const found = moments.get(key);
    const thread = found ? single(key, found) : view.agents?.get(key);
    if (!thread) continue;
    const id = trailStop(key);
    put(
      id,
      {
        nodes: [{ kind: "trail", id, box, thread, current: view.overview && key === view.current }],
        stops: [{ id, rect: box, node: id, activate: { kind: "run", run: key }, moves: {} }],
        lines: [],
        parents: [],
        first: null,
      },
      { x: 0, y: 0 },
    );
    cards.push(id);
  }

  // The thread reads on: a line from the newest stack into the open run.
  const top = keys[0] ? places.get(keys[0]) : undefined;
  if (!view.overview && openBox && top) {
    const at = { x: top.x + top.width, y: top.y + top.height / 2 };
    const to = { x: anchor.x, y: level };
    const id = `f:${view.run}`;
    const area = {
      x: at.x,
      y: Math.min(at.y, to.y) - 2,
      width: Math.max(1, to.x - at.x),
      height: Math.abs(to.y - at.y) + 4,
    };
    nodes.push({
      kind: "lines",
      id,
      box: area,
      lines: fan(id, at, [{ id: root ?? id, at: to, state: "drawn" }]).map((line) => ({
        ...line,
        d: shift(line.d, area),
      })),
    });
    lanes[id] = { box: area, top: area.y, head: area, reach: area, nodes: [id], first: null };
  }

  // A sheet reads along its rows and down; the column reads down.
  const columns = view.overview ? new Set(order.map((key) => places.get(key)!.x)).size || 1 : 1;
  cards.forEach((id, index) => {
    const stop = stops.find((one) => one.id === id)!;
    if (index >= columns) stop.moves.up = cards[index - columns]!;
    if (index + columns < cards.length) stop.moves.down = cards[index + columns]!;
    if (!view.overview) return;
    if (index % columns > 0) stop.moves.left = cards[index - 1]!;
    if (index % columns < columns - 1 && index + 1 < cards.length)
      stop.moves.right = cards[index + 1]!;
  });
  // Right from any stack into the open run; left from it back to the newest stack.
  const rootStop = root ? stops.find((stop) => stop.id === root) : undefined;
  if (rootStop && !view.overview) {
    for (const id of cards) stops.find((stop) => stop.id === id)!.moves.right = rootStop.id;
    if (cards[0]) rootStop.moves.left ??= cards[0];
  }

  const column = keys[0] ? places.get(keys[0]) : undefined;
  const columnLeft = column?.x ?? anchor.x - FLOW.aside - FLOW.stack.width;
  let looseY = column?.y ?? anchor.y;
  for (const { element, lane } of loose) {
    const size = lane.nodes[0]!.box;
    put(
      `e:${element}`,
      lane,
      { x: columnLeft - size.width - FLOW.aside - size.x, y: looseY - size.y },
      { thing: { element }, root: lane.nodes[0]!.id },
    );
    looseY += size.height + FLOW.gap;
  }

  const lead = view.lead ? lanes[view.lead] : undefined;
  const opened = view.run ? lanes[view.run] : undefined;
  const first = lead?.first ?? opened?.first ?? cards[0] ?? null;
  return {
    nodes,
    stops,
    first: stops.some((stop) => stop.id === first) ? first : (stops[0]?.id ?? null),
    lanes,
    parents,
    height: Math.max(0, ...nodes.map((node) => node.box.y + node.box.height)),
    anchor,
  };
}
