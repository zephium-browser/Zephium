import { describe, expect, it } from "vitest";
import { fan, type Kid } from "../lib/fan";

const kids = (ys: number[]): Kid[] =>
  ys.map((y, index) => ({ id: `k${index}`, at: { x: 100, y }, state: "drawn" }));

describe("the lines from a parent to its children", () => {
  const parent = { x: 0, y: 0 };

  it("draws one soft curve to a single child", () => {
    expect(fan("p", parent, kids([40]))).toEqual([
      { from: "p", to: "k0", d: "M 0,0 C 50,0 50,40 100,40", state: "drawn" },
    ]);
  });

  it("draws one complete path per child, without a separate trunk", () => {
    const children = kids(Array.from({ length: 20 }, (_, index) => (index - 10) * 40));
    const lines = fan("p", parent, children);
    expect(lines).toHaveLength(children.length);
    for (const [
      index,
      {
        id,
        at: { y },
      },
    ] of children.entries())
      expect(lines[index]).toEqual({
        from: "p",
        to: id,
        d: y === 0 ? "M 0,0 L 100,0" : `M 0,0 C 50,0 50,${y} 100,${y}`,
        state: "drawn",
      });
    expect(fan("p", parent, [])).toEqual([]);
  });

  it("keeps each child's line state independent of its siblings", () => {
    const children: Kid[] = [
      { id: "above", at: { x: 100, y: -40 }, state: "reading" },
      { id: "level", at: { x: 100, y: 0 }, state: "drawn" },
      { id: "below", at: { x: 100, y: 40 }, state: "refused" },
    ];
    expect(fan("p", parent, children).map(({ to, state }) => [to, state])).toEqual([
      ["above", "reading"],
      ["level", "drawn"],
      ["below", "refused"],
    ]);
  });
});
