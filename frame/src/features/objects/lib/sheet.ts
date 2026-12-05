import { formatValue } from "$shared/ui/data/Chart";
import { yesNo } from "./sheet-fit";
import type { SheetColumn, SheetView } from "./types";

export { filled, fitColumns, sheetWidth, yesNo } from "./sheet-fit";

/** "4/5", "4.5 / 5", "9/10": a score and its scale. */
export function rating(text: string): { value: number; max: number } | null {
  const match = /^\s*(\d+(?:\.\d+)?)\s*\/\s*(\d+)\s*$/u.exec(text);
  if (!match) return null;
  const value = Number(match[1]);
  const max = Number(match[2]);
  return max > 0 && value >= 0 && value <= max ? { value, max } : null;
}

const decimal = (text: string) => {
  const value = Number(text.replace(/[,\s]/gu, ""));
  return text.trim() && Number.isFinite(value) ? value : null;
};

const NUMERIC = new Set<SheetColumn["kind"]>(["number", "money", "percent", "duration"]);
export const numeric = (column: SheetColumn) => NUMERIC.has(column.kind);

/** What a cell sorts and compares by: its number, its score, its yes; text as text. */
export function cellOrder(column: SheetColumn, text: string): number | string | null {
  switch (column.kind) {
    case "number":
    case "money":
    case "percent":
    case "duration":
      return decimal(text);
    case "rating": {
      const score = rating(text);
      return score ? score.value / score.max : null;
    }
    case "yes_no":
      return { yes: 2, partial: 1, no: 0, unknown: null }[yesNo(text)];
    default:
      return text.trim() ? text.trim() : null;
  }
}

/** A figure as a reader expects it: money in its currency, a percent with its sign. */
export function figure(column: SheetColumn, text: string): string {
  const value = decimal(text);
  if (value === null) return text;
  switch (column.kind) {
    case "money":
      return column.currency
        ? formatValue(value, { format: "money", currency: column.currency })
        : formatValue(value);
    case "percent":
      return formatValue(value, { format: "percent" });
    case "duration":
      return column.unit ? formatValue(value) : formatValue(value, { format: "duration" });
    default:
      return formatValue(value);
  }
}

/** The rows holding each column's best value, when the column asks and the values differ. */
export function bests(sheet: Pick<SheetView, "columns" | "rows">): Set<string>[] {
  return sheet.columns.map((column, index) => {
    if (!column.best) return new Set();
    const values = sheet.rows.map((row) => cellOrder(column, row.cells[index] ?? ""));
    const numbers = values.filter((value): value is number => typeof value === "number");
    if (numbers.length < 2) return new Set();
    const target = column.best === "max" ? Math.max(...numbers) : Math.min(...numbers);
    if (numbers.every((value) => value === target)) return new Set();
    return new Set(values.flatMap((value, row) => (value === target ? [String(row)] : [])));
  });
}

/**
 * Each column's largest figure when three or more things compare on it and
 * they differ: their cells draw a bar to that scale. Null where a bar would
 * say nothing (fewer figures, all equal, a negative among them).
 */
export function scales(sheet: Pick<SheetView, "columns" | "rows">): (number | null)[] {
  return sheet.columns.map((column, index) => {
    if (!numeric(column) || column.kind === "percent") return null;
    const numbers = sheet.rows.flatMap((row) => {
      const value = cellOrder(column, row.cells[index] ?? "");
      return typeof value === "number" ? [value] : [];
    });
    if (numbers.length < 3 || numbers.some((value) => value < 0)) return null;
    const top = Math.max(...numbers);
    return top > 0 && numbers.some((value) => value !== top) ? top : null;
  });
}

/** The host a link reads as: no scheme, no www. */
export function host(url: string): string {
  try {
    return new URL(url).hostname.replace(/^www\./u, "");
  } catch {
    return url;
  }
}

/** The subject that is best on most of the measures the sheet marks best, if one is. */
export function pickOf(sheet: Pick<SheetView, "columns" | "rows">): number | null {
  const counts = sheet.rows.map(() => 0);
  for (const best of bests(sheet)) for (const row of best) counts[Number(row)]! += 1;
  const top = Math.max(0, ...counts);
  if (!top || counts.filter((count) => count === top).length > 1) return null;
  return counts.indexOf(top);
}

/** The key a revised cell is known by: its row's name and its column's label. */
export const revisedCell = (row: string, column: string) => `${row}\u0000${column}`;
