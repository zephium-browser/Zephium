import { expect, test } from "vitest";
import { fitColumns, pickOf, scales, sheetWidth } from "../lib/sheet";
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

test("one thing named on several rows reads as a table, not as facing columns", () => {
  const facts: SheetView = {
    id: "f",
    kind: "sheet",
    columns: [
      { label: "", kind: "entity" },
      { label: "Benchmark", kind: "text" },
      { label: "Published value", kind: "text" },
    ],
    rows: [
      { cells: ["Eurostar", "Direct journey duration", "2 hours 16 minutes"] },
      { cells: ["Eurostar", "Advertised starting fare", "£39 one way"] },
      { cells: ["Flight (Heathrow)", "Airport arrival guidance", "2 hours before"] },
    ],
  };
  expect(versus(facts)).toBe(false);
});

test("a sheet stands as wide as its filled columns need, so none waits behind more", () => {
  const sheet: SheetView = {
    id: "w",
    kind: "sheet",
    columns: [
      { label: "Model", kind: "entity" },
      { label: "US price", kind: "money" },
      { label: "Battery", kind: "duration" },
      { label: "Notes", kind: "text" },
    ],
    rows: [
      { cells: ["Sony WH-1000XM6", "$348", "30 h", "Best balance for long flights"] },
      { cells: ["Bose QuietComfort Ultra (1st gen)", "$249", "", "Original generation"] },
      { cells: ["Apple AirPods Max 2", "$549", "20 h", ""] },
    ],
  };
  expect(fitColumns(sheet, sheetWidth(sheet) - 44)).toEqual([1, 2, 3]);
  expect(fitColumns(sheet, sheetWidth(sheet) - 45)).not.toEqual([1, 2, 3]);
});

test("figures three or more things compare on draw bars to their column's largest, and only those", () => {
  const sheet: SheetView = {
    id: "gpus",
    kind: "sheet",
    columns: [
      { label: "Card", kind: "entity" },
      { label: "VRAM", kind: "number", unit: "GB", best: "max" },
      { label: "Bandwidth", kind: "number", unit: "GB/s" },
      { label: "Memory", kind: "text" },
      { label: "Slots", kind: "number" },
    ],
    rows: [
      { cells: ["RTX 5090", "32", "1,792", "GDDR7", "2"] },
      { cells: ["RTX 4090", "24", "1008", "GDDR6X", "2"] },
      { cells: ["RTX 3090", "24", "", "GDDR6X", "2"] },
      { cells: ["RX 7900 XTX", "24", "960", "GDDR6", "2"] },
    ],
  };
  // Bandwidth has three figures (one unknown); slots are all equal; text never draws.
  expect(scales(sheet)).toEqual([null, 32, 1792, null, null]);
  expect(scales({ ...sheet, rows: sheet.rows.slice(0, 2) })).toEqual([
    null,
    null,
    null,
    null,
    null,
  ]);
});
