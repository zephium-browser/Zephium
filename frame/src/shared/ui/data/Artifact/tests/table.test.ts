import { expect, test } from "vitest";
import { bestCells, sortedRows } from "../table";

test("a space-grouped figure sorts by the number it spells", () => {
  const grid = {
    rows: [
      ["a", "1 234"],
      ["b", "999"],
      ["c", "2 000"],
    ],
  };
  expect(sortedRows(grid, { column: 1, descending: false })).toEqual([1, 0, 2]);
  expect(sortedRows(grid, { column: 1, descending: true })).toEqual([2, 0, 1]);
});

test("a grouped decimal keeps its comma as the decimal point", () => {
  const grid = {
    rows: [
      ["a", "1 234,56"],
      ["b", "1 234"],
      ["c", "1 235"],
    ],
  };
  expect(sortedRows(grid, { column: 1, descending: true })).toEqual([2, 0, 1]);
});

test("the best price is the lowest number, grouped or not", () => {
  const grid = {
    columns: ["Name", "Price"],
    rows: [
      ["a", "$1 200"],
      ["b", "$999"],
    ],
  };
  expect(bestCells(grid)).toEqual(new Map([[1, [1]]]));
});
