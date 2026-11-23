import { expect, test } from "vitest";
import { pickOf } from "../lib/sheet";
import type { SheetView } from "../lib/types";
import { versus } from "../lib/versus";

test("a few named things compared stand as columns, and the pick is the one best most often", () => {
  const sheet: SheetView = {
    id: "s",
    kind: "sheet",
    columns: [
      { label: "", kind: "entity" },
      { label: "Price", kind: "money", best: "min" },
      { label: "Pieces", kind: "number", best: "max" },
      { label: "Theme", kind: "text" },
    ],
    rows: [
      { cells: ["Paris", "79.99", "958", "City"] },
      { cells: ["Tower Bridge", "349.99", "3745", "City"] },
      { cells: ["New York", "59.99", "1465", "City"] },
    ],
  };
  expect(versus(sheet)).toBe(true);
  expect(pickOf(sheet)).toBeNull();
  const lighter = {
    ...sheet,
    columns: sheet.columns.map((column, at) =>
      at === 2 ? { ...column, best: "min" as const } : column,
    ),
    rows: [...sheet.rows.slice(0, 2), { cells: ["New York", "59.99", "900", "City"] }],
  };
  expect(pickOf(lighter)).toBe(2);
  expect(versus({ ...sheet, rows: [...sheet.rows, ...sheet.rows] })).toBe(false);
});
