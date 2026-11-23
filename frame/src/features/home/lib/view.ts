import type { Rect, Viewport } from "$shared/canvas";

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
