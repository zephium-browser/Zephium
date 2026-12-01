/** Every size a map is drawn at: the layout is the drawing. */
export const MAP = {
  root: { width: 220, minHeight: 64, failed: 104 },
  /** A branch's lead where it has a real picture. */
  tile: { width: 224, height: 196, picture: { width: 224, height: 116 } },
  /** Everything else: the site's mark, the title and one fact. */
  row: { width: 256, height: 60 },
  sub: { width: 160, height: 28 },
  chip: { height: 40, maxWidth: 448 },
  /** From the root to where the branches part. */
  trunk: 32,
  /** The cable from the fork to a branch's first column. */
  arm: 64,
  columnGap: 32,
  spine: 18,
  rowGap: 8,
  subGap: 4,
  /** A branch's label above its band. */
  label: 22,
  branchGap: 28,
  stub: 120,
  card: { width: 320, least: 240, maxHeight: 440, margin: 16, gap: 12 },
  /** The engine's own page, live inside the moment, where it asks the person to choose. */
  well: { width: 640, height: 440, head: 40 },
} as const;

/** How far one column of each kind reaches, from its spine to the next one's. */
export const PITCH = {
  tile: MAP.spine + MAP.tile.width + MAP.columnGap,
  row: MAP.spine + MAP.row.width + MAP.columnGap,
  sub: MAP.spine + MAP.sub.width + MAP.columnGap,
} as const;

/** Rows a branch's column holds: a tile stands as tall as three. */
export const ROWS = 3;
/** Subpages drawn beside the lead before the rest wait in its card. */
export const LEAD_SUBS = 8;
/** Fewer destinations than this are one branch: a short list, not a sparse tree. */
export const SMALL = 5;
/** The height a map still reading keeps for its branches, so its root stays put as they arrive. */
export const READING_BAND =
  3 * (MAP.label + ROWS * MAP.row.height + (ROWS - 1) * MAP.rowGap) + 2 * MAP.branchGap;
