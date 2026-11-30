import type { Rect } from "$shared/canvas";
import { MAP } from "./size";

export type CardPlace = {
  x: number;
  y: number;
  width: number;
  side: "right" | "left";
  maxHeight: number;
};

type Card = { width: number; least: number; maxHeight: number; margin: number; gap: number };

const area = (a: Rect, b: Rect) =>
  Math.max(0, Math.min(a.x + a.width, b.x + b.width) - Math.max(a.x, b.x)) *
  Math.max(0, Math.min(a.y + a.height, b.y + b.height) - Math.max(a.y, b.y));

/**
 * Where a destination's card stands, in screen space, held inside `room`:
 * top-aligned to its node and beside it, on whichever side hides none of
 * `others`, the map's other nodes. Right of the node comes first, then left
 * of it, then clear of the whole run of nodes level with it, right then
 * left. It narrows to `least` to fit a free side; where no side is free it
 * takes the one hiding least.
 */
export function placeCard(
  node: Rect,
  room: Rect,
  height: number,
  others: readonly Rect[] = [],
  card: Card = MAP.card,
): CardPlace {
  const { margin, gap } = card;
  const top = room.y + margin;
  const bottom = room.y + room.height - margin;
  const start = room.x + margin;
  const end = room.x + room.width - margin;
  const maxHeight = Math.max(0, Math.min(card.maxHeight, bottom - top));
  const tall = Math.min(Math.max(0, height), maxHeight);
  const y = Math.max(top, Math.min(node.y, bottom - tall));
  const level = others.filter((one) => one.y < y + tall && one.y + one.height > y);
  const right = Math.max(node.x + node.width, ...level.map((one) => one.x + one.width));
  const left = Math.min(node.x, ...level.map((one) => one.x));
  const sides: { side: "right" | "left"; edge: number }[] = [
    { side: "right", edge: node.x + node.width + gap },
    { side: "left", edge: node.x - gap },
    { side: "right", edge: right + gap },
    { side: "left", edge: left - gap },
  ];
  let best: (CardPlace & { hidden: number }) | null = null;
  for (const { side, edge } of sides) {
    const free = side === "right" ? end - edge : edge - start;
    if (free < card.least) continue;
    const width = Math.min(card.width, free);
    const x = side === "right" ? edge : edge - width;
    const hidden = others.reduce((sum, one) => sum + area({ x, y, width, height: tall }, one), 0);
    if (!best || hidden < best.hidden) best = { x, y, width, side, maxHeight, hidden };
    if (hidden === 0) break;
  }
  if (best) return { x: best.x, y: best.y, width: best.width, side: best.side, maxHeight };
  const width = Math.min(card.width, Math.max(0, end - start));
  const after = node.x + node.width + gap;
  const side = end - after >= node.x - gap - start ? "right" : "left";
  const x =
    side === "right"
      ? Math.max(start, Math.min(after, end - width))
      : Math.min(Math.max(start, node.x - gap - width), end - width);
  return { x, y, width, side, maxHeight };
}

/**
 * The room less what stands over it: a bar across its foot or top cuts
 * that edge, a panel down its side cuts that side. What does not meet it
 * changes nothing.
 */
export function clearRoom(room: Rect, over: readonly Rect[]): Rect {
  let left = room.x;
  let top = room.y;
  let right = room.x + room.width;
  let bottom = room.y + room.height;
  for (const one of over) {
    if (one.width <= 0 || one.height <= 0) continue;
    if (one.x >= right || one.x + one.width <= left) continue;
    if (one.y >= bottom || one.y + one.height <= top) continue;
    if (one.height >= (bottom - top) / 2) {
      if (one.x + one.width / 2 < (left + right) / 2) left = Math.max(left, one.x + one.width);
      else right = Math.min(right, one.x);
    } else if (one.y + one.height / 2 > (top + bottom) / 2) bottom = Math.min(bottom, one.y);
    else top = Math.max(top, one.y + one.height);
  }
  return { x: left, y: top, width: Math.max(0, right - left), height: Math.max(0, bottom - top) };
}
