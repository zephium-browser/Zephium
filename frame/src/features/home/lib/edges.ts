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

type Room = { width: number; height: number; top: number; bottom: number };

/** The room a pill is given: its gutter at the edge, and the clearance it keeps from what is drawn. */
export const PILL = { width: 132, height: 28, gutter: 16, gap: 12, under: 32, step: 8 } as const;

/**
 * Where a side's pill stands, in screen space: in the gutter at that edge, as
 * near the edge's middle as it can be without coming near anything drawn
 * (`taken`, in screen space). Null when nothing along the gutter is clear.
 */
export function pillSpot(
  side: Side,
  room: Room,
  taken: readonly Rect[],
): { x: number; y: number } | null {
  const along = side === "left" || side === "right";
  const first = along ? room.top + PILL.gap : PILL.gutter;
  const last = along
    ? room.height - room.bottom - PILL.gap - PILL.height
    : room.width - PILL.gutter - PILL.width;
  if (last < first) return null;
  const fixed =
    side === "left"
      ? PILL.gutter
      : side === "right"
        ? room.width - PILL.gutter - PILL.width
        : side === "top"
          ? room.top + PILL.under
          : room.height - room.bottom - PILL.gap - PILL.height;
  const middle = (first + last) / 2;
  const clear = (at: number) => {
    const x = along ? fixed : at;
    const y = along ? at : fixed;
    const pill = {
      x: x - PILL.gap,
      y: y - PILL.gap,
      width: PILL.width + PILL.gap * 2,
      height: PILL.height + PILL.gap * 2,
    };
    return taken.every(
      (box) =>
        box.x >= pill.x + pill.width ||
        box.x + box.width <= pill.x ||
        box.y >= pill.y + pill.height ||
        box.y + box.height <= pill.y,
    )
      ? { x, y }
      : null;
  };
  for (let offset = 0; middle - offset >= first || middle + offset <= last; offset += PILL.step) {
    const spot =
      (middle + offset <= last ? clear(middle + offset) : null) ??
      (offset && middle - offset >= first ? clear(middle - offset) : null);
    if (spot) return spot;
  }
  return null;
}

/** A box on the canvas as it stands on screen through the camera. */
export const onScreen = (box: Rect, camera: Viewport): Rect => ({
  x: box.x * camera.zoom + camera.x,
  y: box.y * camera.zoom + camera.y,
  width: box.width * camera.zoom,
  height: box.height * camera.zoom,
});
