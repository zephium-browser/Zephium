import type { SheetView } from "./types";

/**
 * A sheet that compares a few named things: its subjects stand as columns,
 * each under its mark, and what they are compared on reads down as rows.
 */
export function versus(sheet: Pick<SheetView, "columns" | "rows">): boolean {
  if (sheet.columns[0]?.kind !== "entity") return false;
  if (sheet.rows.length < 2 || sheet.rows.length > 5) return false;
  // Facing columns need a name each: one thing named twice is a list of facts, not a comparison.
  const names = sheet.rows.map((row) => (row.cells[0] ?? "").trim().toLowerCase());
  if (names.some((name) => !name) || new Set(names).size < names.length) return false;
  const measures = sheet.columns.filter(
    (_, index) => index > 0 && sheet.rows.some((row) => (row.cells[index] ?? "").trim()),
  );
  return measures.length >= 2 && measures.length <= 10;
}
