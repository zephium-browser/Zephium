import type { DeskElementKind } from "$domain/desks";

/** How wide each thing the person puts on the desk stands, and how tall before it is drawn. */
export const ELEMENT: Record<DeskElementKind, { width: number; height: number }> = {
  note: { width: 320, height: 168 },
  checklist: { width: 304, height: 176 },
  table: { width: 448, height: 196 },
  calendar: { width: 520, height: 440 },
};
