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
