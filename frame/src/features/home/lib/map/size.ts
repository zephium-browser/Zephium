/** Every size a map is drawn at: the layout is the drawing. */
export const MAP = {
  root: { width: 208, minHeight: 60, failed: 104 },
  /** A page: its site, its title and the first thing it says. */
  row: { width: 288, height: 128 },
  /** A branch's lead with a real picture, as tall as two pages. */
  tile: { width: 288, height: 266, picture: { width: 288, height: 128 } },
  /** The site the query named: its picture, what it says and its main sections. */
  lead: { width: 352, height: 266, picture: { width: 352, height: 120 } },
  sub: { width: 160, height: 28 },
  /** The rest of the results, waiting to be shown. */
  rest: { width: 200, height: 40 },
  chip: { height: 40, maxWidth: 448 },
  /** From the root to where the branches part. */
  trunk: 28,
  /** The cable from the fork to a branch's first column. */
  arm: 56,
  columnGap: 24,
  spine: 16,
  rowGap: 10,
  subGap: 4,
  /** A branch's label above its band. */
  label: 24,
  branchGap: 24,
  stub: 120,
  card: { width: 320, least: 240, maxHeight: 440, margin: 16, gap: 12 },
  /** The engine's own page, live inside the moment, where it asks the person to choose. */
  well: { width: 640, height: 440, head: 40 },
} as const;

/** How far one column of each kind reaches, from its spine to the next one's. */
export const PITCH = {
  lead: MAP.spine + MAP.lead.width + MAP.columnGap,
  tile: MAP.spine + MAP.tile.width + MAP.columnGap,
  row: MAP.spine + MAP.row.width + MAP.columnGap,
  sub: MAP.spine + MAP.sub.width + MAP.columnGap,
} as const;

/** Rows a branch's column holds: a tile stands as tall as two. */
export const ROWS = 2;
/** A branch this short or shorter stands in one row. */
export const ONE_ROW = 2;
/** Rows a column holds in a map of one kind, which has no other branches below it. */
export const LIST_ROWS = 3;
/**
 * Pages a map shows at rest beside the site it names, of each kind and in
 * all; the rest wait behind More. A wide window takes in more.
 */
export const REST = { narrow: { each: 6, most: 12 }, wide: { each: 8, most: 18 } } as const;
/** Pages a map keeps at rest however little room it has. */
export const MIN_SHOWN = 3;
/**
 * How tall a map may stand at rest, as the height its room shows at this
 * zoom: taller than the window takes in at a reading zoom, so a dozen pages
 * show and the rest of the map is a pan away.
 */
export const EXTENDS_TO = 0.55;
/** A window this wide or wider shows more of each map. */
export const WIDE = 1480;
/** Sections the lead's card names as chips; the rest wait in its card. */
export const LEAD_SUBS = 6;
/** Fewer destinations than this are one branch: a short list, not a sparse tree. */
export const SMALL = 5;
/** The height a map still reading keeps for its branches, so its root stays put as they arrive. */
export const READING_BAND =
  MAP.label + MAP.tile.height + 2 * (MAP.label + MAP.row.height) + 2 * MAP.branchGap;
