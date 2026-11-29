import type { Rect } from "$shared/canvas";
import { MAP } from "./size";

export type CardPlace = { x: number; y: number; side: "right" | "left"; maxHeight: number };

/**
 * Where a destination's card stands, in screen space: beside its node on the
 * side with room, right first, top-aligned to it and held inside `room`, the
 * part of the desk clear of the field, the island and the left side. Where
 * neither side has the whole card's width it takes the roomier one. It never
 * grows past the room's height.
 */
export function placeCard(
  node: Rect,
  room: Rect,
  height: number,
  card: { width: number; maxHeight: number; margin: number; gap: number } = MAP.card,
): CardPlace {
  const { width, margin, gap } = card;
  const top = room.y + margin;
  const bottom = room.y + room.height - margin;
  const start = room.x + margin;
  const end = room.x + room.width - margin;
  const right = node.x + node.width + gap;
  const left = node.x - gap - width;
  const fitsRight = right + width <= end;
  const fitsLeft = left >= start;
  const side = fitsRight || (!fitsLeft && end - right >= node.x - gap - start) ? "right" : "left";
  const x =
    side === "right"
      ? Math.max(start, Math.min(right, end - width))
      : Math.min(Math.max(start, left), end - width);
  const maxHeight = Math.max(0, Math.min(card.maxHeight, bottom - top));
  const tall = Math.min(Math.max(0, height), maxHeight);
  const y = Math.max(top, Math.min(node.y, bottom - tall));
  return { x, y, side, maxHeight };
}
