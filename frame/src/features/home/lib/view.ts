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
  const cut = above.filter((box) => top(box) < edge && bottom(box) > 0);
  if (!cut.length) return view;
  const hide = Math.max(...above.map(bottom));
  if (top(lead) - hide >= floor) return { ...view, y: view.y - hide };
  return { ...view, y: view.y + Math.max(...cut.map((box) => edge - top(box))) };
}
