import { expect, test } from "vitest";
import { codeLines } from "../code";

// Rust counts lines with str::lines(): split on a newline, drop a carriage
// return at the end of each line, and count nothing at all for empty text.
test("an empty text has no lines", () => {
  expect(codeLines("")).toEqual([]);
});

test("a final newline ends the last line instead of starting one", () => {
  expect(codeLines("a")).toEqual(["a"]);
  expect(codeLines("a\n")).toEqual(["a"]);
  expect(codeLines("a\r\n")).toEqual(["a"]);
  expect(codeLines("a\n\n")).toEqual(["a", ""]);
  expect(codeLines("\n")).toEqual([""]);
});

test("a bare carriage return ends a line, and one inside a line stays", () => {
  expect(codeLines("a\r")).toEqual(["a"]);
  expect(codeLines("a\r\r\n")).toEqual(["a\r"]);
  expect(codeLines("a\r\nb\rc")).toEqual(["a", "b\rc"]);
});
