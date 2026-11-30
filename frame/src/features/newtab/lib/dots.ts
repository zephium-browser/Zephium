/** The camera over the desk: a world point lands at `world * zoom + (x, y)` on the ground. */
type GroundView = { x: number; y: number; zoom: number };

/** A rectangle, on screen or in the desk's own (world) units as named. */
export type GroundRect = { x: number; y: number; width: number; height: number };

/** Where the light stands on screen, as an ellipse. */
export type GroundFocus = { x: number; y: number; rx: number; ry: number };

export type Ground = {
  /** The ground's size on screen. */
  width: number;
  height: number;
  /** The camera; none for a desk with nothing drawn on it. */
  view?: GroundView | null;
  /** Where the light stands, on screen. */
  focus?: GroundFocus | null;
  /** What stands on the ground, on screen: the dots open round each. */
  clear?: readonly GroundRect[] | null;
};

/** The desk's grain: one dot may stand in each cell this many world units wide. */
const SPACING = 18;
/** Zoomed out, dots thin so they never stand closer than this on screen. */
const LEAST_GAP = 15;
/** How far the clearing round a control reaches before the dots are whole again. */
const CLEAR_MARGIN = 56;
/** The ground's own edges dissolve over this much of the screen. */
const EDGE = 80;
/** No ground draws more than this many dots, however large the window. */
export const MAX_DOTS = 14_000;
/** No frame reads more cells than this; past it, a coarser nested set is read. */
const MAX_CELLS = 60_000;
/** A side longer than this is drawn as if it were this long. */
export const MAX_SIDE = 8192;
/** Alpha is drawn in this many steps, so a redraw is a handful of fills. */
export const ALPHA_STEPS = 32;

const MAX_PIXELS = 2 * 1024 * 1024;

export function groundScale(width: number, height: number, density: number): number {
  if (!Number.isFinite(width) || !Number.isFinite(height) || width < 1 || height < 1) return 0;
  return Math.min(
    Number.isFinite(density) && density > 0 ? density : 1,
    1,
    MAX_SIDE / Math.max(width, height),
    Math.sqrt(MAX_PIXELS / width / height),
  );
}

const IDENTITY: GroundView = { x: 0, y: 0, zoom: 1 };

const smooth = (t: number) => t * t * (3 - 2 * t);

/** Soft pools of grain, as fractions of the light's own ellipse: where, how wide, how strong. */
const POOLS = [
  { x: -0.62, y: -0.5, r: 0.62, a: 1 },
  { x: 0.7, y: 0.42, r: 0.7, a: 0.9 },
  { x: -0.1, y: 0.78, r: 0.42, a: 0.55 },
  { x: 0.5, y: -0.7, r: 0.36, a: 0.5 },
] as const;

/**
 * How much grain a point of the ground shows, from 0 to 1. The grid is even
 * everywhere; what varies is where it can be seen: a few soft pools that
 * stand in the window, not on the desk, so the grain comes and goes under
 * the work as the desk moves and is never a sheet of dots.
 */
function nearness(sx: number, sy: number, ground: Ground): number {
  const focus = ground.focus;
  if (!focus) return 0;
  const px = (sx - focus.x) / Math.max(1, focus.rx);
  const py = (sy - focus.y) / Math.max(1, focus.ry);
  let shown = 0;
  for (const pool of POOLS) {
    const d = Math.hypot(px - pool.x, py - pool.y) / pool.r;
    shown = Math.max(shown, pool.a * Math.exp(-d * d * 1.6));
  }
  return shown;
}

/** The ground opens round a control on it: no dots under it, a soft margin beside it. */
function clearing(x: number, y: number, clear: readonly GroundRect[] | null | undefined): number {
  if (!clear) return 1;
  let open = 1;
  for (const rect of clear) {
    const dx = Math.max(rect.x - x, 0, x - (rect.x + rect.width));
    const dy = Math.max(rect.y - y, 0, y - (rect.y + rect.height));
    open = Math.min(open, smooth(Math.min(1, Math.hypot(dx, dy) / CLEAR_MARGIN)));
  }
  return open;
}

/**
 * The dots of a ground, as runs of screen x, screen y and an alpha step from
 * 1 to ALPHA_STEPS. Each dot belongs to a place on the desk, so the field
 * pans and zooms with the camera; zoomed out it thins rather than crowding.
 * The dots stand on an even grid and show in soft pools.
 * Bounded by MAX_DOTS.
 */
export function writeGroundDots(ground: Ground, out: Float32Array): number {
  const { width, height } = ground;
  if (!(width > 0) || !(height > 0)) return 0;
  const w = Math.min(width, MAX_SIDE);
  const h = Math.min(height, MAX_SIDE);
  const view = ground.view ?? IDENTITY;
  const zoom = Number.isFinite(view.zoom) && view.zoom > 0.01 ? view.zoom : 1;
  const ox = Number.isFinite(view.x) ? view.x : 0;
  const oy = Number.isFinite(view.y) ? view.y : 0;

  const i0 = Math.floor(-ox / zoom / SPACING) - 1;
  const i1 = Math.ceil((w - ox) / zoom / SPACING) + 1;
  const j0 = Math.floor(-oy / zoom / SPACING) - 1;
  const j1 = Math.ceil((h - oy) / zoom / SPACING) + 1;
  // Zoomed out, or with too many cells to read, only every stride-th cell
  // counted from the desk's origin is read: the spacing stays even, a pan
  // never reshuffles the dots, and each set holds the next.
  const pitch = SPACING * zoom;
  let level = 1;
  while (pitch * level < LEAST_GAP) level *= 2;
  const cells = (i1 - i0) * (j1 - j0);
  let stride = level;
  while (cells > MAX_CELLS * stride * stride) stride *= 2;
  // The finer set fades in as the zoom nears it, so no dot ever pops.
  const fade =
    stride > 1 && stride === level && cells <= (MAX_CELLS * stride * stride) / 4
      ? smooth(Math.min(1, Math.max(0, ((pitch * stride) / 2 / LEAST_GAP - 0.6) / 0.4)))
      : 0;
  const step = fade > 0 ? stride / 2 : stride;
  const firstRow = Math.ceil(j0 / step) * step;
  const firstColumn = Math.ceil(i0 / step) * step;

  const limit = Math.min(MAX_DOTS, Math.floor(out.length / 3)) * 3;
  let n = 0;
  for (let j = firstRow; j <= j1 && n < limit; j += step)
    for (let i = firstColumn; i <= i1 && n < limit; i += step) {
      const share = i % stride === 0 && j % stride === 0 ? 1 : fade;
      const wx = (i + 0.5) * SPACING;
      const wy = (j + 0.5) * SPACING;
      const sx = wx * zoom + ox;
      const sy = wy * zoom + oy;
      if (sx < 0 || sy < 0 || sx > w || sy > h) continue;
      const edge = smooth(Math.min(1, Math.min(sx, sy, w - sx, h - sy) / EDGE));
      const strength = nearness(sx, sy, ground) * edge * clearing(sx, sy, ground.clear);
      const alpha = Math.round(strength * share * ALPHA_STEPS);
      if (alpha < 1) continue;
      out[n++] = sx;
      out[n++] = sy;
      out[n++] = Math.min(ALPHA_STEPS, alpha);
    }
  return n;
}
