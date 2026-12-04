import type { SheetColumn, SheetView } from "./types";

type YesNo = "yes" | "no" | "partial" | "unknown";
export const yesNo = (text: string): YesNo => {
  const value = text.trim().toLowerCase();
  return value === "yes" || value === "no" || value === "partial" ? value : "unknown";
};

/** A column that says something in some row: one empty in every row is left out. */
export function filled(sheet: Pick<SheetView, "columns" | "rows">, index: number): boolean {
  const column = sheet.columns[index];
  return sheet.rows.some((row) => {
    const cell = (row.cells[index] ?? "").trim();
    return !!cell && !(column?.kind === "yes_no" && yesNo(cell) === "unknown");
  });
}

/** The room a typed column takes at reading size, padding included. */
const ROOM: Partial<Record<SheetColumn["kind"], number>> = {
  money: 104,
  number: 88,
  percent: 80,
  duration: 96,
  date: 120,
  yes_no: 72,
  rating: 104,
  tag: 128,
  link: 160,
};
/** Kinds that say the most in the least room, first; text follows, shortest first. */
const TELLING: SheetColumn["kind"][] = [
  "money",
  "yes_no",
  "rating",
  "number",
  "percent",
  "duration",
  "tag",
  "date",
  "entity",
  "link",
];
/** A character of body text, a cell's padding, the widest a text column grows before it wraps. */
const CHAR = 7;
const PAD = 24;
const MEASURE = 240;

type Sized = Pick<SheetView, "columns" | "rows">;

// A heading wraps between its words: a column needs its longest word, not its whole name.
const word = (sheet: Sized, index: number) =>
  Math.max(0, ...(sheet.columns[index]?.label ?? "").split(/\s+/u).map((part) => part.length));
const longest = (sheet: Sized, index: number) =>
  Math.max(word(sheet, index), ...sheet.rows.map((row) => (row.cells[index] ?? "").trim().length));
const subjectRoom = (sheet: Sized) => Math.min(220, longest(sheet, 0) * CHAR + 40);
function room(sheet: Sized, index: number): number {
  const fixed = ROOM[sheet.columns[index]!.kind];
  if (fixed) return Math.max(fixed, word(sheet, index) * CHAR + PAD);
  // Text wraps: it needs its longest word and a fair measure, not its whole length.
  return Math.min(MEASURE, Math.max(96, Math.ceil(longest(sheet, index) * 0.55) * CHAR)) + PAD;
}
const shown = (sheet: Sized) =>
  sheet.columns
    .map((_, index) => index)
    .slice(1)
    .filter((index) => filled(sheet, index));

/**
 * The width a sheet's card needs to show every filled column, its padding
 * included; a sheet still empty keeps room for all its columns.
 */
export function sheetWidth(sheet: Sized): number {
  const filledOnes = shown(sheet);
  const columns = filledOnes.length ? filledOnes : sheet.columns.map((_, index) => index).slice(1);
  return 44 + subjectRoom(sheet) + columns.reduce((sum, index) => sum + room(sheet, index), 0);
}

/**
 * The columns a sheet shows in the width it has, in their own order: its
 * subject always, then the typed columns that say most in least room, then
 * text, shortest first. What does not fit waits behind "more columns".
 */
export function fitColumns(sheet: Sized, width: number): number[] {
  const rank = (index: number) => {
    const kind = sheet.columns[index]!.kind;
    return TELLING.includes(kind)
      ? TELLING.indexOf(kind)
      : TELLING.length + longest(sheet, index) / 100;
  };
  const candidates = shown(sheet).sort((a, b) => rank(a) - rank(b) || a - b);
  let left = width - subjectRoom(sheet);
  const kept: number[] = [];
  for (const index of candidates) {
    const need = room(sheet, index);
    if (need > left) continue;
    kept.push(index);
    left -= need;
  }
  return kept.sort((a, b) => a - b);
}
