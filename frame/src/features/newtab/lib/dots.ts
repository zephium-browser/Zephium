/** The camera over the desk: a world point lands at `world * zoom + (x, y)` on the ground. */
type GroundView = { x: number; y: number; zoom: number };

/** A rectangle, on screen or in the desk's own (world) units as named. */
export type GroundRect = { x: number; y: number; width: number; height: number };

/** Where the work is on screen, as an ellipse: used before there is a camera. */
export type GroundFocus = { x: number; y: number; rx: number; ry: number };

export type Ground = {
  /** The ground's size on screen. */
  width: number;
  height: number;
  /** The camera; none for a desk with nothing drawn on it. */
  view?: GroundView | null;
  /** The work's bounds on the desk, in world units: the dots gather round it. */
  work?: GroundRect | null;
  /** Where to gather with no work on the desk, on screen. */
  focus?: GroundFocus | null;
  /** A control standing on the ground, on screen: the dots open round it. */
  clear?: GroundRect | null;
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
/** How far a dot may stray from its cell's middle, as a share of the cell: no lattice, and no clumps. */
const JITTER = 0.6;
/** At this strength every cell holds its dot; below it the field dissolves by grains. */
const WHOLE = 0.45;
/** Alpha is drawn in this many steps, so a redraw is a handful of fills. */
export const ALPHA_STEPS = 16;

const IDENTITY: GroundView = { x: 0, y: 0, zoom: 1 };

/** A cheap integer hash, stable across runs, so a ground never shimmers. */
function hash(x: number, y: number, seed: number): number {
  let h = Math.imul(x | 0, 0x27d4eb2d) ^ Math.imul(y | 0, 0x165667b1) ^ Math.imul(seed, 0x9e3779b1);
  h = Math.imul(h ^ (h >>> 15), 0x85ebca6b);
  h = Math.imul(h ^ (h >>> 13), 0xc2b2ae35);
  return ((h ^ (h >>> 16)) >>> 0) / 4294967296;
}

const smooth = (t: number) => t * t * (3 - 2 * t);

function noise(x: number, y: number, seed: number): number {
  const gx = Math.floor(x);
  const gy = Math.floor(y);
  const fx = smooth(x - gx);
  const fy = smooth(y - gy);
  const a = hash(gx, gy, seed);
  const b = hash(gx + 1, gy, seed);
  const c = hash(gx, gy + 1, seed);
  const d = hash(gx + 1, gy + 1, seed);
  return a + (b - a) * fx + (c - a) * fy + (a - b - c + d) * fx * fy;
}

/** Two octaves, so an edge wanders rather than following a curve. */
const fbm = (x: number, y: number, seed: number) =>
  0.65 * noise(x, y, seed) + 0.35 * noise(x * 2.3 + 17.1, y * 2.3 - 9.4, seed + 9);

/** How near a point is to the work, from 0 to 1, before the ground's grain. */
function nearness(
  wx: number,
  wy: number,
  sx: number,
  sy: number,
  ground: Ground,
  seed: number,
): number {
  // The reach wanders with slow noise: no two directions fade alike.
  const warp = 0.62 + 0.76 * fbm(wx / 420, wy / 420, seed + 31);
  if (ground.work) {
    const { x, y, width, height } = ground.work;
    const dx = Math.max(x - wx, 0, wx - (x + width));
    const dy = Math.max(y - wy, 0, wy - (y + height));
    const reach = 240 + 0.22 * Math.max(width, height);
    const d = (Math.hypot(dx, dy) / reach) * warp;
    return Math.exp(-d * d * 1.5);
  }
  const focus = ground.focus;
  if (!focus) return 0;
  const dx = (sx - focus.x) / Math.max(1, focus.rx);
  const dy = (sy - focus.y) / Math.max(1, focus.ry);
  const d = Math.hypot(dx, dy) * warp;
  return Math.exp(-d * d * 1.15);
}

/** The ground opens round a control on it: no dots under it, a soft margin beside it. */
function clearing(x: number, y: number, clear: GroundRect | null | undefined): number {
  if (!clear) return 1;
  const dx = Math.max(clear.x - x, 0, x - (clear.x + clear.width));
  const dy = Math.max(clear.y - y, 0, y - (clear.y + clear.height));
  return smooth(Math.min(1, Math.hypot(dx, dy) / CLEAR_MARGIN));
}

/**
 * The dots of a ground, as runs of screen x, screen y and an alpha step from
 * 1 to ALPHA_STEPS. Each dot belongs to a place on the desk, so the field
 * pans and zooms with the camera; zoomed out it thins rather than crowding.
 * A dot strays round its cell's middle, so there is no lattice to see and no
 * two dots clump, and the field fades by grains along a wandering edge, so
 * it draws no rings.
 * Bounded by MAX_DOTS.
 */
export function groundDots(ground: Ground, seed = 7): Float32Array {
  const { width, height } = ground;
  if (!(width > 0) || !(height > 0)) return new Float32Array(0);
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
  const cells = (every: number) => ((i1 - i0) / every) * ((j1 - j0) / every);
  let stride = level;
  while (cells(stride) > MAX_CELLS) stride *= 2;
  // The finer set fades in as the zoom nears it, so no dot ever pops.
  const fade =
    stride > 1 && stride === level && cells(stride / 2) <= MAX_CELLS
      ? smooth(Math.min(1, Math.max(0, ((pitch * stride) / 2 / LEAST_GAP - 0.6) / 0.4)))
      : 0;
  const step = fade > 0 ? stride / 2 : stride;
  const first = (start: number) => Math.ceil(start / step) * step;
  const coarse = (index: number) => ((index % stride) + stride) % stride === 0;

  const out = new Float32Array(MAX_DOTS * 3);
  let n = 0;
  for (let j = first(j0); j <= j1 && n < out.length; j += step)
    for (let i = first(i0); i <= i1 && n < out.length; i += step) {
      const share = coarse(i) && coarse(j) ? 1 : fade;
      const wx = (i + (1 - JITTER) / 2 + JITTER * hash(i, j, seed + 1)) * SPACING;
      const wy = (j + (1 - JITTER) / 2 + JITTER * hash(i, j, seed + 2)) * SPACING;
      const sx = wx * zoom + ox;
      const sy = wy * zoom + oy;
      if (sx < 0 || sy < 0 || sx > w || sy > h) continue;
      const edge = smooth(Math.min(1, Math.min(sx, sy, w - sx, h - sy) / EDGE));
      const strength =
        nearness(wx, wy, sx, sy, ground, seed) *
        (0.55 + 0.45 * fbm(wx / 160, wy / 160, seed)) *
        edge *
        clearing(sx, sy, ground.clear);
      // Whole where the work is, so it reads as a surface; fewer grains only
      // where it dissolves, so the field ends without a line.
      if (hash(i, j, seed + 3) >= smooth(Math.min(1, strength / WHOLE))) continue;
      const grain = 0.8 + 0.2 * hash(i, j, seed + 4);
      const alpha = Math.ceil(Math.sqrt(strength) * grain * share * ALPHA_STEPS);
      if (alpha < 1) continue;
      out[n++] = sx;
      out[n++] = sy;
      out[n++] = Math.min(ALPHA_STEPS, alpha);
    }
  return out.subarray(0, n);
}
