import { expect, test } from "vitest";
import { folderLabel } from "../lib/folder-label";

test.each([
  ["/Users/qa/Zephium/Tasks/Parser", "~/Zephium/Tasks/Parser"],
  [String.raw`C:\Users\qa\Zephium\Tasks\Parser`, String.raw`~\Zephium\Tasks\Parser`],
  [String.raw`\\?\C:\Users\qa\Parser`, String.raw`~\Parser`],
  ["/Users/", "/Users/"],
  ["/Volumes/Archive/Users/qa/Parser", "/Volumes/Archive/Users/qa/Parser"],
  [String.raw`\\host\share\Users\qa`, String.raw`\\host\share\Users\qa`],
  ["", ""],
])("formats %s for display", (path, expected) => {
  const { head, tail } = folderLabel(path);
  expect(head + tail).toBe(expected);
});

test("splits a path without splitting a supplementary character", () => {
  expect(folderLabel("/🧪ab")).toEqual({ head: "/🧪", tail: "ab" });
});
