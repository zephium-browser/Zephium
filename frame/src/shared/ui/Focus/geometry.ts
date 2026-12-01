/** Regular reads at the kind's own size; large is the same view taken nearly to the edges. */
export type FocusSize = "regular" | "large";

export type FocusFrame = { left: number; top: number; width: number; height: number };

const MARGIN: Record<FocusSize, number> = { regular: 48, large: 24 };
const NARROWEST = 280;
const SHORTEST = 200;

/**
 * Where the view stands in `bounds`: regular is `preferred` kept 48 px from
 * every edge, large is `bounds` less 24 px. `natural` is the height its
 * content draws at when the view hugs it; null fills the tallest it may be.
 */
export function focusFrame(
  bounds: Pick<DOMRect, "left" | "top" | "width" | "height">,
  preferred: { width: number; height: number },
  size: FocusSize,
  natural: number | null = null,
): FocusFrame {
  const margin = MARGIN[size];
  const roomWidth = Math.max(0, bounds.width - margin * 2);
  const roomHeight = Math.max(0, bounds.height - margin * 2);
  const large = size === "large";
  const width = Math.min(
    bounds.width,
    Math.max(NARROWEST, large ? roomWidth : Math.min(preferred.width, roomWidth)),
  );
  const tallest = Math.min(
    bounds.height,
    Math.max(SHORTEST, large ? roomHeight : Math.min(preferred.height, roomHeight)),
  );
  const height = natural ? Math.min(tallest, Math.max(SHORTEST, Math.ceil(natural))) : tallest;
  return {
    left: bounds.left + (bounds.width - width) / 2,
    top: bounds.top + (bounds.height - height) / 2,
    width,
    height,
  };
}

type Box = { left: number; top: number; right: number; bottom: number };

/**
 * The room left in `bounds` once the chrome standing over it stays in sight:
 * what stands in its upper half pushes the top down, the rest lifts the bottom.
 */
export function keepClear(bounds: FocusFrame, chrome: readonly Box[]): FocusFrame {
  const right = bounds.left + bounds.width;
  const end = bounds.top + bounds.height;
  const middle = bounds.top + bounds.height / 2;
  let top = bounds.top;
  let bottom = end;
  for (const box of chrome) {
    if (box.right <= bounds.left || box.left >= right || box.bottom <= bounds.top || box.top >= end)
      continue;
    if ((box.top + box.bottom) / 2 < middle) top = Math.max(top, box.bottom);
    else bottom = Math.min(bottom, box.top);
  }
  return { left: bounds.left, top, width: bounds.width, height: Math.max(0, bottom - top) };
}
