import { expect, test } from "vitest";
import { initialsOf } from "../avatar";

test("a decorated name keeps the initials of the words that carry a letter", () => {
  // Emoji around a name are ordinary; the letters are in the middle word.
  expect(initialsOf("🔥 Work 🔥")).toBe("W");
  expect(initialsOf("🎉 Ada 🎉")).toBe("A");
  expect(initialsOf("🎉 Ada 🎉 Lovelace")).toBe("AL");
});

test("ordinary names keep their first and last word's initials", () => {
  expect(initialsOf("Ada Lovelace")).toBe("AL");
  expect(initialsOf("Ada van Lovelace")).toBe("AL");
  expect(initialsOf("Ada")).toBe("A");
  expect(initialsOf("  Ada   Lovelace  ")).toBe("AL");
});

test("a name with no letter or digit has no initials to draw", () => {
  expect(initialsOf("🎉")).toBe("");
  expect(initialsOf("🙂🙂")).toBe("");
  expect(initialsOf("")).toBe("");
});
