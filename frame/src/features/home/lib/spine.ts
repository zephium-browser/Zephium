import { bounds, overlaps, snap, type Point } from "$shared/canvas";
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

/** Finished work folded into a stack: where it ended, its question, how many pages. */
export const TRAIL = { width: 248, height: 88, gap: 20 } as const;
/** From the column of stacks across to the work open beside it. */
const STACKED = 56;
/** From a moment's right edge to the follow-up that grew from it. */
export const FOLLOW = 96;
const ROOM = 48;
/** An overview longer than a row reads as a page of cards, at most this wide. */
const SHEET = { row: 6, columns: 8, aspect: 2.2 } as const;

export type SpineView = View & {
  /** The desk's threads, oldest first. */
  threads: readonly ThreadView[];
  /** The thread drawn open; the newest when it is not on the desk. */
  current: string | null;
  /** Every thread stands as its card, the current one marked. */
  overview: boolean;
  /** Moments the person moved by hand: automatic layout never moves them. */
  pinned?: (thing: DeskThing) => DeskPlacement | undefined;
  /** Maps their host stands folded: each draws as its chip, even in the open thread. */
  folded?: (search: string) => boolean;
  /** Newer work stands elsewhere on the desk: no thread is drawn open, each folds to its card. */
  settled?: boolean;
  /** What else stands on the desk: the thread drawn open keeps below it, its spine with it. */
  around?: readonly Box[];
};

export const trailStop = (thread: string) => `tr:${thread}`;

const startOf = (key: string, minutes: number) => {
  const [year, month, date] = key.split("-").map(Number);
  return new Date(year!, month! - 1, date!, 0, minutes).getTime();
};

type Item =
  | { at: number; thread: ThreadView }
  | { at: number; address: Entry & { kind: "address" }; day: string };

/**
 * The desk: the current thread open and read left to right, each follow-up
 * growing right from the node it was asked from, and every finished thread
 * folded into a stack in one column at its left, the newest at the top.
 */
export function spine(days: readonly DeskDay[], view: SpineView): Laid {
  const nodes: HomeNode[] = [];
  const stops: Stop[] = [];
  const parents = new Map<string, string>();
  const lanes: Record<string, LaidLane> = Object.create(null) as Record<string, LaidLane>;
  const held = new Map<string, { entry: Entry; day: string }>();
  for (const day of days)
    for (const entry of day.entries) held.set(entry.id, { entry, day: day.key });
  const threads = view.threads.filter((thread) => thread.moments.some((one) => held.has(one.id)));
  const open =
    view.overview || view.settled
      ? null
      : (threads.find((thread) => thread.id === view.current) ?? threads.at(-1) ?? null);
  const items: Item[] = [
    ...threads.map((thread) => ({ at: thread.created, thread })),
    ...[...held.values()].flatMap(({ entry, day }) =>
      entry.kind === "address" ? [{ at: startOf(day, entry.at), address: entry, day }] : [],
    ),
  ].sort((a, b) => a.at - b.at);
  const drawn = view.overview || !!view.settled || items.length > 1;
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
  /** Down past anything placed by hand that the box would cover, and past other work with `above` to spare. */
  const clear = (box: Box, above = 0) => {
    const blocks = [
      ...taken.map((other) => ({ other, room: 0 })),
      ...(view.around ?? []).map((other) => ({ other, room: above })),
    ].sort((a, b) => a.other.y - b.other.y);
    let y = box.y;
    for (let moved = true; moved;) {
      moved = false;
      for (const { other, room } of blocks)
        if (overlaps({ ...box, y: y - room, height: box.height + room }, other)) {
          y = snap(other.y + other.height + ROOM + room);
          moved = true;
        }
    }
    return y;
  };

  // The person's own things stay where they put them; one not placed yet waits left of the spine.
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

  // The open thread, read left to right: each moment, then each follow-up right of all before it.
  const roots: string[] = [];
  const drawnBoxes: Box[] = [];
  let anchor: Box | undefined;
  if (open) {
    const unfolded = open.moments.filter((one) => !view.folded?.(one.id));
    const shown = { ...view, open: [...view.open, ...unfolded.map((one) => one.id)] };
    let right = -Infinity;
    for (const [index, moment] of open.moments.entries()) {
      const found = held.get(moment.id);
      if (!found) continue;
      const lane = laidEntry(found.entry, 0, found.day, shown);
      if (!lane.nodes.length) continue;
      const box = bounds(lane.nodes.map((node) => node.box))!;
      const head = lane.head ?? lane.nodes[0]!.box;
      const thing = { search: moment.id };
      const pinned = view.pinned?.(thing);
      let delta: Point;
      let source: Box | undefined;
      if (pinned)
        delta = { x: pinned.x - lane.nodes[0]!.box.x, y: pinned.y - lane.nodes[0]!.box.y };
      else if (index === 0 || right === -Infinity) {
        delta = { x: -box.x, y: -box.y };
        delta.y = clear({ ...box, x: 0, y: 0 }) - box.y;
      } else {
        const from = moment.from;
        source =
          (from && stops.find((stop) => stop.id === from.node)?.rect) ??
          (from && lanes[from.moment]?.head) ??
          lanes[open.moments[index - 1]!.id]?.head;
        const middle = source ? source.y + source.height / 2 : 0;
        const level = snap(middle - (head.y + head.height / 2 - box.y));
        delta = { x: right + FOLLOW - box.x, y: level - box.y };
        delta.y = clear({ ...box, x: box.x + delta.x, y: level }) - box.y;
      }
      if (source) {
        const to = { x: head.x + delta.x, y: head.y + delta.y + head.height / 2 };
        const at = { x: source.x + source.width, y: source.y + source.height / 2 };
        const lines = fan(`f:${moment.id}`, at, [
          { id: lane.stops[0]?.id ?? moment.id, at: to, state: "drawn" },
        ]);
        const area = {
          x: at.x,
          y: Math.min(at.y, to.y) - 2,
          width: to.x - at.x,
          height: Math.abs(to.y - at.y) + 4,
        };
        nodes.push({
          kind: "lines",
          id: `f:${moment.id}`,
          box: area,
          lines: lines.map((line) => ({ ...line, d: shift(line.d, area) })),
        });
      }
      const laid = put(moment.id, lane, delta, {
        thing,
        root: lane.nodes[0]!.id,
        ...(pinned ? { placement: pinned } : {}),
      });
      if (source) {
        const area = nodes.find((node) => node.id === `f:${moment.id}`)!.box;
        laid.nodes = [`f:${moment.id}`, ...laid.nodes];
        laid.box = bounds([laid.box, area])!;
        laid.reach = bounds([laid.reach, area])!;
      }
      anchor ??= laid.head;
      // A settled map ends where it draws, not where the room it kept for reading ends.
      const ends = lane.nodes.map((node) => {
        const at = moved(node.box, delta);
        return node.kind === "map" && node.search.state !== "reading"
          ? at.x + node.laid.content.x + node.laid.content.width
          : at.x + at.width;
      });
      if (!pinned) right = Math.max(right, ...ends);
      // What the spine must stand clear of: every place drawn, not the lane's whole extent.
      for (const stop of lane.stops) drawnBoxes.push(moved(stop.rect, delta));
      for (const node of lane.nodes) {
        const at = moved(node.box, delta);
        if (node.kind === "map") {
          const { content } = node.laid;
          drawnBoxes.push({ ...content, x: at.x + content.x, y: at.y + content.y });
        } else if (node.kind !== "lines") drawnBoxes.push(at);
      }
      if (lane.stops[0]) roots.push(lane.stops[0].id);
    }
  }

  // Finished work folds into stacks, one column left of the open thread, the newest at the top.
  // The open thread is drawn, so it has no stack. The overview lays every stack out as a sheet.
  const lined = items.filter((item) => !(anchor && "thread" in item && item.thread === open));
  const sizeOf = (item: Item) =>
    "thread" in item ? { width: TRAIL.width, height: TRAIL.height } : SIZE.address;
  const placed: { item: Item; box: Box }[] = [];
  let columns = lined.length;
  if (view.overview) {
    columns =
      lined.length > SHEET.row
        ? Math.min(
            SHEET.columns,
            Math.ceil(
              Math.sqrt(
                (lined.length * SHEET.aspect * (TRAIL.height + TRAIL.gap)) /
                  (TRAIL.width + TRAIL.gap),
              ),
            ),
          )
        : lined.length;
    lined.forEach((item, index) => {
      const size = sizeOf(item);
      const cell = {
        x: (index % columns) * (TRAIL.width + TRAIL.gap),
        y: Math.floor(index / columns) * (TRAIL.height + TRAIL.gap),
      };
      placed.push({
        item,
        box: { ...cell, y: cell.y + (TRAIL.height - size.height) / 2, ...size },
      });
    });
  } else if (drawn) {
    const left = (anchor?.x ?? 0) - STACKED - TRAIL.width;
    let y = anchor ? anchor.y : 0;
    for (const item of [...lined].reverse()) {
      const size = sizeOf(item);
      const box = { x: left, y, ...size };
      box.y = clear(box);
      placed.push({ item, box });
      y = box.y + size.height + TRAIL.gap;
    }
  }
  const cards: string[] = [];
  for (const { item, box } of placed) {
    if ("thread" in item) {
      const { thread } = item;
      const id = trailStop(thread.id);
      put(
        id,
        {
          nodes: [
            {
              kind: "trail",
              id,
              box,
              thread,
              current: thread === open || (view.overview && thread.id === view.current),
            },
          ],
          stops: [
            {
              id,
              rect: box,
              node: id,
              activate: { kind: "thread", thread: thread.id },
              moves: {},
            },
          ],
          lines: [],
          parents: [],
          first: null,
        },
        { x: 0, y: 0 },
      );
      cards.push(id);
      continue;
    }
    const { address } = item;
    const id = `t:${address.id}`;
    put(
      address.id,
      {
        nodes: [{ kind: "address", id, box, entry: address }],
        stops: [
          { id, rect: box, node: id, activate: { kind: "address", entry: address.id }, moves: {} },
        ],
        lines: [],
        parents: [],
        first: null,
      },
      { x: 0, y: 0 },
      address.page ? { thing: { page: address.page }, root: id } : {},
    );
    cards.push(id);
  }
  // A sheet reads along its rows and down; the column reads down.
  cards.forEach((id, index) => {
    const stop = stops.find((one) => one.id === id)!;
    const step = view.overview ? columns : 1;
    if (index >= step) stop.moves.up = cards[index - step]!;
    if (index + step < cards.length) stop.moves.down = cards[index + step]!;
    if (!view.overview) return;
    if (index % columns > 0) stop.moves.left = cards[index - 1]!;
    if (index % columns < columns - 1 && index + 1 < cards.length)
      stop.moves.right = cards[index + 1]!;
  });
  const columnLeft = placed[0]?.box.x ?? anchor?.x ?? 0;
  let looseY = placed[0]?.box.y ?? anchor?.y ?? 0;
  for (const { element, lane } of loose) {
    const size = lane.nodes[0]!.box;
    put(
      `e:${element}`,
      lane,
      { x: columnLeft - size.width - STACKED - size.x, y: looseY - size.y },
      { thing: { element }, root: lane.nodes[0]!.id },
    );
    looseY += size.height + TRAIL.gap;
  }

  // Right from any stack into the thread open beside them; left from it back to the newest.
  const root = roots[0] && stops.find((stop) => stop.id === roots[0]);
  if (root && !view.overview) {
    for (const id of cards) stops.find((stop) => stop.id === id)!.moves.right = root.id;
    if (cards[0]) root.moves.left ??= cards[0];
  }
  roots.forEach((id, index) => {
    const stop = stops.find((one) => one.id === id)!;
    if (index > 0) stop.moves.left ??= roots[index - 1]!;
    if (index < roots.length - 1) stop.moves.right ??= roots[index + 1]!;
  });

  const lead = view.lead ? lanes[view.lead] : undefined;
  const opening = open?.moments.find((one) => lanes[one.id]);
  const first =
    lead?.first ??
    (opening ? lanes[opening.id]!.first : null) ??
    (open && drawn ? trailStop(open.id) : null) ??
    (view.overview ? cards.at(-1) : cards[0]) ??
    null;
  return {
    nodes,
    stops,
    first: stops.some((stop) => stop.id === first) ? first : (stops[0]?.id ?? null),
    lanes,
    parents,
    height: Math.max(0, ...nodes.map((node) => node.box.y + node.box.height)),
  };
}
