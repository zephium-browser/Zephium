import { describe, expect, it } from "vitest";
import { choose, held, MAX_SELECTED } from "../lib/selection";

describe("what is selected on the desk", () => {
  it("is one thing after a click, and a click on it alone keeps it", () => {
    expect(choose(["a", "b"], "c", false)).toEqual(["c"]);
    expect(choose(["c"], "c", false)).toEqual(["c"]);
  });

  it("adds or takes out one thing with a key held", () => {
    expect(choose(["a"], "b", true)).toEqual(["a", "b"]);
    expect(choose(["a", "b"], "a", true)).toEqual(["b"]);
  });

  it("holds at most its limit, letting the oldest go", () => {
    const full = Array.from({ length: MAX_SELECTED }, (_, index) => `s${index}`);
    const next = choose(full, "new", true);
    expect(next).toHaveLength(MAX_SELECTED);
    expect(next[0]).toBe("s1");
    expect(next.at(-1)).toBe("new");
  });

  it("keeps only what the desk still draws", () => {
    expect(held(["a", "b", "c"], new Set(["c", "a"]))).toEqual(["a", "c"]);
  });
});
