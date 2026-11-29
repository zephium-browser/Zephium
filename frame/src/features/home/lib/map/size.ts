/** Every size a map is drawn at: the layout is the drawing. */
export const MAP = {
  root: { width: 220, minHeight: 64, failed: 104 },
  lead: { width: 248, height: 252, picture: { width: 236, height: 133 } },
  node: { width: 184, height: 164, picture: { width: 172, height: 86 } },
  sub: { width: 160, height: 28 },
  chip: { height: 40, maxWidth: 448 },
  stationGap: 36,
  spine: 18,
  rowGap: 14,
  subGap: 4,
  caption: 20,
  pad: 6,
  stub: 120,
  card: { width: 320, maxHeight: 440, margin: 16, gap: 12 },
} as const;

/** How far one station of each kind reaches, from its spine to the next one's. */
export const PITCH = {
  node: MAP.spine + MAP.node.width + MAP.stationGap,
  lead: MAP.spine + MAP.lead.width + MAP.stationGap,
  sub: MAP.spine + MAP.sub.width + MAP.stationGap,
} as const;

/** Subpages drawn beside the lead before the rest wait in its card. */
export const LEAD_SUBS = 8;
export const ROWS = { min: 3, max: 5 } as const;
/** The most destinations the engine names in a map's first ring. */
export const FIRST_RING = 12;
/** Room kept clear of the desk's edge when the map's rows are chosen. */
export const EDGE_ROOM = 96;
