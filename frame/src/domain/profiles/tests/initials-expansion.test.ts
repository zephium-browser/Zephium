import { expect, test } from "vitest";
import { initialsOf } from "../avatar";

test("a letter that grows when uppercased still gives one initial", () => {
  // "ß" uppercases to "SS" and "ﬃ" to "FFI": one letter per chosen word,
  // not every letter the case mapping adds.
  expect(initialsOf("🎉 ß Ada 🎉")).toBe("SA");
  expect(initialsOf("ß Ada")).toBe("SA");
  expect(initialsOf("ﬃ Work")).toBe("FW");
  expect(initialsOf("ﬁ x")).toBe("FX");
  expect(initialsOf("ß ß")).toBe("SS");
});

test("ordinary and letterless names keep what they drew", () => {
  expect(initialsOf("Ada Lovelace")).toBe("AL");
  expect(initialsOf("Ada van Lovelace")).toBe("AL");
  expect(initialsOf("Ada")).toBe("A");
  expect(initialsOf("🎉")).toBe("");
});
