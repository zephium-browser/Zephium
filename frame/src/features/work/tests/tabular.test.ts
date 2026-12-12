import { describe, expect, it } from "vitest";
import { columnTypes } from "../lib/board/tabular";

const types = (label: string, cells: string[]) =>
  columnTypes(
    [label],
    cells.map((cell) => [cell]),
  );

describe("columnTypes", () => {
  it("reads a month and a day as a date, not an amount", () => {
    expect(types("Date", ["May 5", "May 12"])).toEqual([{ label: "Date", type: "date" }]);
    expect(types("Date", ["Jan 1, 2026", "Mar 3, 2026"])).toEqual([
      { label: "Date", type: "date" },
    ]);
  });

  it("keeps amounts, plain numbers and links as they read", () => {
    expect(types("Price", ["USD 20", "USD 30"])).toEqual([{ label: "Price", type: "money" }]);
    expect(types("Count", ["1000-2000", "3000-4000"])).toEqual([
      { label: "Count", type: "number" },
    ]);
    expect(types("Count", ["1000-20", "3000-40"])).toEqual([{ label: "Count", type: "number" }]);
    expect(types("Count", ["12", "1,234"])).toEqual([{ label: "Count", type: "number" }]);
    expect(types("Link", ["https://a.test/x", "https://b.test/y"])).toEqual([
      { label: "Link", type: "link" },
    ]);
    expect(types("Date", ["2026-05-05", "2026-05-12"])).toEqual([{ label: "Date", type: "date" }]);
  });
});
