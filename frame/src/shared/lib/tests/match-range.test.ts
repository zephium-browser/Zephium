import { describe, expect, it, vi } from "vitest";
import { matchRange } from "../match-range";

/** Where a string's drawn characters begin and end. */
function boundaries(text: string): Set<number> {
  const edges = new Set([0]);
  for (const { index, segment } of new Intl.Segmenter(undefined, {
    granularity: "grapheme",
  }).segment(text))
    edges.add(index + segment.length);
  return edges;
}

describe("matchRange", () => {
  it("finds the query where it first appears, trimmed and folded", () => {
    expect(matchRange("Night Drive", "drive")).toEqual([6, 11]);
    expect(matchRange("Night Drive", "  DRIVE ")).toEqual([6, 11]);
    expect(matchRange("Night Drive", "night")).toEqual([0, 5]);
    expect(matchRange("Night Drive", "x")).toBeNull();
    expect(matchRange("Night Drive", "   ")).toBeNull();
  });

  it("keeps Unicode lowercase matching on a Turkish system", () => {
    const lower = String.prototype.toLocaleLowerCase;
    const locale = vi.spyOn(String.prototype, "toLocaleLowerCase").mockImplementation(function (
      this: string,
    ) {
      return lower.call(this, "tr");
    });
    try {
      expect(matchRange("ISTANBUL", "istanbul")).toEqual([0, 8]);
      expect(matchRange("İstanbul", "istanbul")).toBeNull();
    } finally {
      locale.mockRestore();
    }
  });

  it("maps a folded match back through a character that lowercases longer", () => {
    // İ lowercases to i + combining dot, so offsets in the folded string are
    // not offsets in the title.
    expect(matchRange("İstanbul", "i")).toEqual([0, 1]);
    expect(matchRange("İstanbul", "stanbul")).toEqual([1, 8]);
  });

  it("keeps a match inside one drawn character whole", () => {
    // A query can name part of a character drawn from several code points:
    // a letter and its accent, a family of people. A span that cut it in
    // two would be marked in pieces and drawn as separate characters.
    expect(matchRange("e\u0301clair", "e")).toEqual([0, 2]);
    for (const [title, query] of [
      ["e\u0301clair", "e"],
      ["family 👨‍👩‍👧‍👦", "👩"],
      ["İstanbul", "i"],
    ] as const) {
      const span = matchRange(title, query);
      expect(span).not.toBeNull();
      const edges = boundaries(title);
      expect(edges.has(span![0]), `${title} start`).toBe(true);
      expect(edges.has(span![1]), `${title} end`).toBe(true);
      expect(title.slice(span![0], span![1]).toLocaleLowerCase()).toContain(
        query.toLocaleLowerCase(),
      );
    }
  });

  it("follows a caller's own folding", () => {
    const plain = (value: string) => value.toLowerCase();
    expect(matchRange("Night Drive", "drive", plain)).toEqual([6, 11]);
  });
});
