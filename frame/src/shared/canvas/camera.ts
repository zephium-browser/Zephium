import type { Rect } from "./lanes";
import type { Point } from "./lines";

export type Viewport = { x: number; y: number; zoom: number };
/** What can be seen of the canvas: its size, and how much of its top and bottom the chrome covers. */
export type Room = { width: number; height: number; top: number; bottom: number };

/** An item centred in the room at a zoom, never closer than 24 to the room's start. */
export function centreOn(rect: Rect, room: Room, zoom = 1): Viewport {
  return {
    x: Math.max(24, (room.width - rect.width * zoom) / 2) - rect.x * zoom,
    y:
      room.top +
      Math.max(0, (room.height - room.bottom - room.top - rect.height * zoom) / 2) -
      rect.y * zoom,
    zoom,
  };
}

/**
 * The view that holds a span across the room's width: at 100% when it fits,
 * down to `least`; wider still, its right end stays in view.
 */
export function frameSpan(
  rect: { x: number; y: number; width: number },
  room: { width: number; top: number },
  air = 64,
  least = 0.5,
): Viewport {
  const space = Math.max(1, room.width - air * 2);
  const zoom = Math.max(least, Math.min(1, space / Math.max(1, rect.width)));
  const over = Math.max(0, rect.width * zoom - space);
  return { x: air - rect.x * zoom - over, y: room.top + 40 - rect.y * zoom, zoom };
}

/** How close an arriving map is seen from, and how far it may go to fit. */
export const ARRIVAL = { zoom: 1, least: 0.6, start: 48, top: 48, air: 24 } as const;

/**
 * Where a map arriving on the desk is seen from: its root at the room's
 * start, its trunk across the middle of the band between the chrome above
 * and below, at 100% where the whole of `extent` fits beside it, else from as
 * far as fits, never further than `least`. `trunk` is the root's left edge on
 * the trunk; while the map still grows the same trunk lands in the same place.
 */
export function frameArrival(
  extent: Rect,
  trunk: Point,
  room: Room,
  zoom: number = ARRIVAL.zoom,
  least: number = ARRIVAL.least,
): Viewport {
  const top = room.top + ARRIVAL.top;
  const bottom = room.height - room.bottom - ARRIVAL.air;
  const middle = (top + Math.max(top, bottom)) / 2;
  const across = Math.max(1, room.width - ARRIVAL.start - ARRIVAL.air);
  const reach = Math.max(1, extent.x + extent.width - trunk.x);
  const above = Math.max(1, trunk.y - extent.y);
  const below = Math.max(1, extent.y + extent.height - trunk.y);
  const half = Math.max(1, (bottom - top) / 2);
  const fit = Math.min(across / reach, half / Math.max(above, below));
  const level = Math.max(Math.min(least, zoom), Math.min(zoom, fit));
  return { x: ARRIVAL.start - trunk.x * level, y: middle - trunk.y * level, zoom: level };
}

/** How near a desk opening on all it holds is seen from; further off, it opens on a part of it. */
export const OPENING = { least: 0.6, air: 48 } as const;

/** The zoom, up to 100%, that holds all of `content` in the band the chrome leaves. */
export function fitZoom(content: Rect, room: Room, air: number = OPENING.air): number {
  const width = Math.max(1, room.width - air * 2);
  const height = Math.max(1, room.height - room.top - room.bottom - air * 2);
  return Math.min(1, width / Math.max(1, content.width), height / Math.max(1, content.height));
}

/**
 * All of `content` centred in the band the chrome leaves, as close as it
 * fits up to 100% and never further than `least`. Where it still does not
 * fit, its start stays in view.
 */
export function fitContent(
  content: Rect,
  room: Room,
  least: number,
  air: number = OPENING.air,
): Viewport {
  const zoom = Math.max(least, fitZoom(content, room, air));
  const band = room.height - room.top - room.bottom;
  const across = (room.width - content.width * zoom) / 2;
  const down = (band - content.height * zoom) / 2;
  return {
    x: Math.max(air, across) - content.x * zoom,
    y: room.top + Math.max(air, down) - content.y * zoom,
    zoom,
  };
}

/**
 * Actual size, kept on what is seen: the point in the middle stays where it
 * is while it lies on something, else the nearest box comes to the middle.
 */
export function actualSize(view: Viewport, room: Room, boxes: readonly Rect[]): Viewport {
  const middle = { x: room.width / 2, y: (room.top + room.height - room.bottom) / 2 };
  const at = { x: (middle.x - view.x) / view.zoom, y: (middle.y - view.y) / view.zoom };
  let nearest: Rect | null = null;
  let best = Infinity;
  for (const box of boxes) {
    const dx = Math.max(box.x - at.x, 0, at.x - box.x - box.width);
    const dy = Math.max(box.y - at.y, 0, at.y - box.y - box.height);
    const distance = dx * dx + dy * dy;
    if (distance < best) {
      best = distance;
      nearest = box;
    }
  }
  if (!nearest || best === 0) return { x: middle.x - at.x, y: middle.y - at.y, zoom: 1 };
  return centreOn(nearest, room, 1);
}

/** The least pan that brings a rect into the room with `air` around it; null when it is in view. */
export function reveal(rect: Rect, view: Viewport, room: Room, air = 48): Viewport | null {
  const left = rect.x * view.zoom + view.x;
  const top = rect.y * view.zoom + view.y;
  const right = left + rect.width * view.zoom;
  const bottom = top + rect.height * view.zoom;
  const shift = (from: number, to: number, min: number, max: number) =>
    to - from > max - min ? min - from : to > max ? max - to : from < min ? min - from : 0;
  const dx = shift(left, right, air, room.width - air);
  const dy = shift(top, bottom, room.top + air, room.height - room.bottom - air);
  if (Math.abs(dx) < 1 && Math.abs(dy) < 1) return null;
  return { ...view, x: view.x + dx, y: view.y + dy };
}

/** A canvas point in client coordinates. */
export const toScreen = (point: Point, origin: Point, view: Viewport): Point => ({
  x: origin.x + point.x * view.zoom + view.x,
  y: origin.y + point.y * view.zoom + view.y,
});

/** Where a client point lands on the canvas. */
export const toCanvas = (client: Point, origin: Point, view: Viewport): Point => ({
  x: (client.x - origin.x - view.x) / view.zoom,
  y: (client.y - origin.y - view.y) / view.zoom,
});

/** A `cubic-bezier()` token as a function of time, for the flow's own tween. */
export function bezier(token: string): (t: number) => number {
  const [a, b, c, d] = (token.match(/-?[\d.]+/gu) ?? []).map(Number);
  if ([a, b, c, d].some((value) => value === undefined || Number.isNaN(value))) return (t) => t;
  const at = (p: number, q: number, u: number) =>
    3 * p * u * (1 - u) ** 2 + 3 * q * u ** 2 * (1 - u) + u ** 3;
  return (t) => {
    let low = 0;
    let high = 1;
    for (let step = 0; step < 24; step++) {
      const mid = (low + high) / 2;
      if (at(a!, c!, mid) < t) low = mid;
      else high = mid;
    }
    return at(b!, d!, (low + high) / 2);
  };
}
