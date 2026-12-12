import { expect, test } from "vitest";
import { clipGraphemes } from "../grapheme";

test("a cut keeps a joined emoji, a flag and an accent whole", () => {
  expect(clipGraphemes("👩🏽‍💻👩🏽‍💻", 9)).toBe("👩🏽‍💻");
  expect(clipGraphemes("🇫🇷🇩🇪", 6)).toBe("🇫🇷");
  expect(clipGraphemes("e\u0301e\u0301", 3)).toBe("e\u0301");
});

test("text within the length is returned as it is", () => {
  expect(clipGraphemes("Work", 4)).toBe("Work");
  expect(clipGraphemes("", 0)).toBe("");
});

test("a cut is at most the length asked for", () => {
  const text = "👩🏽‍💻".repeat(10);
  for (let max = 0; max < 20; max++)
    expect(clipGraphemes(text, max).length).toBeLessThanOrEqual(max);
});
