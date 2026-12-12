import { describe, expect, test } from "vitest";
import { emojiOf, firstGrapheme } from "../lib/space-look";

describe("a space's mark", () => {
  test("keeps a joined emoji whole", () => {
    expect(firstGrapheme("👩🏽‍💻 Dev")).toBe("👩🏽‍💻");
  });

  test("keeps a flag whole", () => {
    expect(firstGrapheme("🇫🇷 Français")).toBe("🇫🇷");
  });

  test("keeps an accent on its letter", () => {
    expect(firstGrapheme("e\u0301clair")).toBe("e\u0301");
  });

  test("reads a plain name as its first letter", () => {
    expect(firstGrapheme("Work")).toBe("W");
  });

  test("is empty when there is nothing to show", () => {
    expect(firstGrapheme("")).toBe("");
  });

  test("still tells an emoji icon from a plain one", () => {
    expect(emojiOf("🚀")).toBe("🚀");
    expect(emojiOf("Work")).toBeNull();
  });
});
