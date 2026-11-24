import { bounds, type Rect, type Viewport } from "$shared/canvas";

/**
 * A view the desk goes to by itself, moved so that nothing drawn above
 * `lead` stands cut by the window's top edge or under what stands there
 * (`edge`), where its last line would read as a stray label. What is above
 * goes out of sight, or comes whole into it when going would leave the
 * lead's top above `floor`.
 */
export function clearOfTop(
  view: Viewport,
  lead: Rect,
  above: readonly Rect[],
  floor: number,
  edge = 0,
): Viewport {
  const top = (box: Rect) => box.y * view.zoom + view.y;
  const bottom = (box: Rect) => top(box) + box.height * view.zoom;
  let cut = false;
  let hide = 0;
  for (const box of above) {
    const end = bottom(box);
    hide = Math.max(hide, end);
    if (top(box) < edge && end > 0) cut = true;
  }
  if (!cut) return view;
  if (top(lead) - hide >= floor) return { ...view, y: view.y - hide };

  // A shift can bring a hidden box into view. Visit the closest bottoms first.
  let shift = 0;
  for (const box of above.toSorted((a, b) => b.y + b.height - (a.y + a.height))) {
    const needed = edge - top(box);
    if (shift < needed && bottom(box) + shift > 0) shift = needed;
  }
  return { ...view, y: view.y + shift };
}

/** The room the desk is seen in, and how much of its top and foot the window covers. */
export type Room = { width: number; height: number; top: number; bottom: number };

/** How far in from the room's edges the desk sets what it goes to. */
export const EDGE = 48;
/** The furthest a tree is seen from to show more of it, where its words still read. */
const FURTHEST = 0.8;
/** The furthest a request's head is seen from so all of it reads across the room. */
export const ACROSS = 0.75;
export const DESK_MIN_ZOOM = 0.3;

/**
 * The view moved the least that brings all of `head` into sight: under the
 * window's band at the top, over its foot, and in from the sides. Where it
 * cannot all fit, its start, the words asked, comes first.
 */
export function keepInView(view: Viewport, head: Rect, room: Room): Viewport {
  const left = head.x * view.zoom + view.x;
  const top = head.y * view.zoom + view.y;
  const right = left + head.width * view.zoom;
  const bottom = top + head.height * view.zoom;
  const margin = EDGE / 2;
  const floor = room.top + EDGE / 4;
  let dx = Math.min(0, room.width - margin - right);
  if (left + dx < margin) dx = margin - left;
  let dy = Math.min(0, room.height - room.bottom - EDGE / 4 - bottom);
  if (top + dy < floor) dy = floor - top;
  return dx === 0 && dy === 0 ? view : { ...view, x: view.x + dx, y: view.y + dy };
}

export function frameRestoredCards(
  view: Viewport,
  cards: Rect,
  first: Rect,
  room: Room,
  lead?: Rect,
): Viewport {
  const width = room.width - EDGE;
  const height = room.height - room.top - room.bottom - EDGE / 2;
  const fit = (box: Rect) => Math.min(view.zoom, width / box.width, height / box.height);
  const overview = lead && bounds([cards, lead]);
  if (overview && fit(overview) >= DESK_MIN_ZOOM)
    return keepInView({ ...view, zoom: fit(overview) }, overview, room);
  const zoom = fit(cards);
  return zoom >= DESK_MIN_ZOOM
    ? keepInView({ ...view, zoom }, cards, room)
    : keepInView(view, first, room);
}

/**
 * Where the desk goes to show a request in front. Its head reads across the
 * room; all it takes in stands a little high where there is air to spare, or
 * centred in all the room there is, seen from a little further off when it is
 * tall. Its neighbours above are kept whole or out of sight if that costs it
 * nothing of its foot, a finished request shows its result, and its head is
 * always in sight.
 */
export function settle(
  room: Room,
  lane: { reach: Rect; head: Rect; focus?: Rect },
  above: readonly Rect[] = [],
): Viewport {
  const { reach, head, focus } = lane;
  const top = room.top + EDGE / 2;
  const space = room.height - room.bottom - EDGE / 2 - top;
  const across = Math.max(ACROSS, (room.width - EDGE * 2) / Math.max(1, head.width));
  const zoom = Math.min(1, across, Math.max(FURTHEST, space / Math.max(1, reach.height)));
  const tall = reach.height * zoom;
  const y =
    tall <= space
      ? top + (space - tall) * 0.4
      : room.top + (room.height - room.top - room.bottom - tall) / 2;
  let next: Viewport = { x: EDGE - reach.x * zoom, y: y - reach.y * zoom, zoom };
  const cleared = clearOfTop(next, reach, above, room.top + EDGE / 4, room.top);
  if ((reach.y + reach.height) * zoom + cleared.y <= room.height - room.bottom) next = cleared;
  if (focus) {
    const right = (focus.x + focus.width) * zoom + next.x;
    if (right > room.width - EDGE) next = { ...next, x: next.x - (right - room.width + EDGE) };
  }
  return keepInView(next, head, room);
}
