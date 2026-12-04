import { describe, expect, it } from "vitest";
import { grow, MAX_DEPTH } from "../tree";

describe("growing trees", () => {
  it("breaks a loop where it closes and keeps every item once", () => {
    const grown = grow([
      { id: "a", parent: "c" },
      { id: "b", parent: "a" },
      { id: "c", parent: "b" },
    ]);
    const ids: string[] = [];
    const walk = (nodes: readonly (typeof grown)[number][]) =>
      nodes.forEach((node) => {
        ids.push(node.item.id);
        walk(node.children);
      });
    walk(grown);
    expect(ids.sort()).toEqual(["a", "b", "c"]);
  });

  it("stops a chain deeper than it can draw", () => {
    const chain = Array.from({ length: MAX_DEPTH + 5 }, (_, n) => ({
      id: `p${n}`,
      parent: n ? `p${n - 1}` : null,
    }));
    let depth = 0;
    for (let node = grow(chain)[0]; node?.children[0]; node = node.children[0]) depth++;
    expect(depth).toBe(MAX_DEPTH);
  });
});
