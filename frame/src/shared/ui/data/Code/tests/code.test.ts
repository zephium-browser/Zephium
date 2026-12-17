import { expect, test } from "vitest";
import { codeLines } from "../code";

// Rust counts lines with str::lines(): split on a newline, drop a carriage
// return only before a newline, and count nothing at all for empty text.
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

test("a bare carriage return is preserved even at the end", () => {
  expect(codeLines("a\r")).toEqual(["a\r"]);
  expect(codeLines("a\r\r\n")).toEqual(["a\r"]);
  expect(codeLines("a\r\nb\rc")).toEqual(["a", "b\rc"]);
});
