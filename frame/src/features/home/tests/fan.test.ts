import { describe, expect, it } from "vitest";
import { fan, type Kid } from "../lib/fan";

const kids = (ys: number[]): Kid[] =>
  ys.map((y, index) => ({ id: `k${index}`, at: { x: 100, y }, state: "drawn" }));

describe("the lines from a parent to its children", () => {
  const parent = { x: 0, y: 0 };

  it("leaves level, turns twice at radius 12 and enters level along the spine 18 past the parent", () => {
    const [line] = fan("p", parent, kids([40]));
    expect(line).toMatchObject({ from: "p", to: "k0", state: "drawn" });
    expect(line!.d).toMatch(
      /^M 0,0 L 6,0 C [\d.]+,0 18,[\d.]+ 18,12 L 18,28 C 18,[\d.]+ [\d.]+,40 30,40 L 100,40$/u,
    );
  });

  it("reduces the radius when the vertical or horizontal run is short", () => {
    const [low] = fan("p", parent, kids([-8]));
    const [close] = fan("p", parent, [{ id: "close", at: { x: 10, y: 40 }, state: "drawn" }]);
    expect(low!.d).toMatch(/^M 0,0 L 14,0 C .* 18,-4 L 18,-4 C .* 22,-8 L 100,-8$/u);
    expect(close!.d).toMatch(/^M 0,0 L 0,0 C .* 5,5 L 5,35 C .* 10,40 L 10,40$/u);
  });

  it("draws one complete path per child, without a separate trunk", () => {
    const children = kids(Array.from({ length: 20 }, (_, index) => (index - 10) * 40));
    const lines = fan("p", parent, children);
    expect(lines).toHaveLength(children.length);
    for (const [index, child] of children.entries()) {
      const line = lines[index]!;
      expect(line).toMatchObject({ from: "p", to: child.id, state: child.state });
      expect(line.d.startsWith("M 0,0 ")).toBe(true);
      expect(line.d.endsWith(`L 100,${child.at.y}`)).toBe(true);
      if (child.at.y === 0) expect(line.d).toBe("M 0,0 L 100,0");
    }
    expect(fan("p", parent, [])).toEqual([]);
  });

  it.each([-1, 1])("shares the departure and spine exactly on side %s", (side) => {
    const paths = (ys: number[]) => fan("p", parent, kids(ys.map((y) => y * side)));
    const departure = (d: string) => d.split(" L ").slice(0, 2).join(" L ");
    const level = (d: string) => d.split(" L ")[1]?.split(" C ")[0]?.split(",")[1];
    const spine = (d: string) => d.split(" L ")[2]?.split(" C ")[0]?.split(",")[0];
    const [near, far] = paths([40, 80]);
    expect(departure(near!.d)).toBe(departure(far!.d));
    expect(spine(near!.d)).toBe("18");
    expect(spine(far!.d)).toBe("18");

    // A child too near for two full turns stays on the way out longer and joins the same spine.
    const [tight, distant] = paths([8, 80]);
    const leaves = (d: string) => Number(d.split(" L ")[1]?.split(",")[0]);
    expect(leaves(tight!.d)).toBeGreaterThan(leaves(distant!.d));
    expect(leaves(tight!.d)).toBeLessThan(18);
    expect(level(tight!.d)).toBe(level(distant!.d));
    expect(tight!.d).toContain(" 18,");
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
