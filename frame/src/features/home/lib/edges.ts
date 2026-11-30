import type { Rect, Viewport } from "$shared/canvas";

export type Side = "left" | "right" | "top" | "bottom";

/**
 * What stands wholly outside the room seen, by the edge it is past, with the
 * one nearest the view to go to. The room is the canvas host less the chrome
 * over its top and bottom.
 */
export function outside(
  things: readonly { id: string; box: Rect }[],
  camera: Viewport,
  room: { width: number; height: number; top: number; bottom: number },
): Map<Side, { count: number; nearest: string }> {
  const zoom = camera.zoom > 0 ? camera.zoom : 1;
  const seen = {
    left: -camera.x / zoom,
    top: (room.top - camera.y) / zoom,
    right: (room.width - camera.x) / zoom,
    bottom: (room.height - room.bottom - camera.y) / zoom,
  };
  const middle = { x: (seen.left + seen.right) / 2, y: (seen.top + seen.bottom) / 2 };
  const sides = new Map<Side, { count: number; nearest: string; distance: number }>();
  for (const { id, box } of things) {
    const past = {
      left: seen.left - (box.x + box.width),
      right: box.x - seen.right,
      top: seen.top - (box.y + box.height),
      bottom: box.y - seen.bottom,
    };
    const side = (Object.keys(past) as Side[])
      .filter((key) => past[key] > 0)
      .sort((a, b) => past[b] - past[a])[0];
    if (!side) continue;
    const distance = Math.hypot(
      box.x + box.width / 2 - middle.x,
      box.y + box.height / 2 - middle.y,
    );
    const held = sides.get(side);
    if (!held) sides.set(side, { count: 1, nearest: id, distance });
    else {
      held.count++;
      if (distance < held.distance) Object.assign(held, { nearest: id, distance });
    }
  }
  return new Map(
    [...sides].map(([side, { count, nearest }]) => [side, { count, nearest }] as const),
  );
}
