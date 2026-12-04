import type { Viewport } from "./camera";
import type { Rect } from "./lanes";

/** Whether a rect reaches within `screens` screens of the view, on any side. */
function within(rect: Rect, view: Viewport, width: number, height: number, screens: number) {
  const left = -view.x / view.zoom - (width * screens) / view.zoom;
  const top = -view.y / view.zoom - (height * screens) / view.zoom;
  const right = left + (width * (2 * screens + 1)) / view.zoom;
  const bottom = top + (height * (2 * screens + 1)) / view.zoom;
  return !(
    rect.x > right ||
    rect.y > bottom ||
    rect.x + rect.width < left ||
    rect.y + rect.height < top
  );
}

/** Content draws once an item comes within a screen, and lets go past three. */
const NEAR = { enter: 1, leave: 3 } as const;

/** The items that have come within a screen of the view, on any side, and were not near before. */
export function cameNear(
  items: Iterable<{ id: string; rect: Rect }>,
  near: ReadonlySet<string>,
  view: Viewport,
  width: number,
  height: number,
): string[] {
  const added: string[] = [];
  for (const { id, rect } of items)
    if (!near.has(id) && within(rect, view, width, height, NEAR.enter)) added.push(id);
  return added;
}

/**
 * The near items now more than three screens away: their content is let go and
 * they stand as empty boxes of their size until they come near again. The wide
 * margin keeps an ordinary pan from drawing the same content twice.
 */
export function wentFar(
  items: Iterable<{ id: string; rect: Rect }>,
  near: ReadonlySet<string>,
  view: Viewport,
  width: number,
  height: number,
): string[] {
  const gone: string[] = [];
  for (const { id, rect } of items)
    if (near.has(id) && !within(rect, view, width, height, NEAR.leave)) gone.push(id);
  return gone;
}

/** Seen from far under half size, with a margin either way so a pinch around the line doesn't flicker. */
const FAR = { below: 0.5, above: 0.6 } as const;
export const seenFar = (far: boolean, zoom: number) => (far ? zoom <= FAR.above : zoom < FAR.below);
