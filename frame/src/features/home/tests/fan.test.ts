import { describe, expect, it } from "vitest";
import { fan, type Kid } from "../lib/fan";

const kids = (ys: number[], x = 100): Kid[] =>
  ys.map((y, index) => ({ id: `k${index}`, at: { x, y }, state: "drawn" }));
const numbers = (d: string) => d.match(/-?\d+(?:\.\d+)?/gu)!.map(Number);

describe("the lines from a parent to its children", () => {
  it("is one soft curve to a single child", () => {
    const lines = fan("p", { x: 0, y: 0 }, kids([40]));
    expect(lines).toHaveLength(1);
    expect(lines[0]).toMatchObject({ to: "k0", full: null });
    expect(lines[0]!.d).toContain(" C ");
  });

  it("is one trunk and a short branch into each child, however many there are", () => {
    const ys = Array.from({ length: 20 }, (_, index) => index * 40);
    const lines = fan("p", { x: 0, y: 0 }, kids(ys));
    const trunks = lines.filter((line) => line.to === null);
    expect(trunks).toHaveLength(1);
    expect(lines).toHaveLength(21);
    for (const branch of lines.filter((line) => line.to !== null)) {
      const xs = numbers(branch.d).filter((_, index) => index % 2 === 0);
      expect(Math.min(...xs)).toBe(50);
      expect(Math.max(...xs)).toBe(100);
    }
    // The trunk goes down once, from the first child to the last.
    const down = numbers(trunks[0]!.d);
    expect(Math.max(...down.filter((_, index) => index % 2 === 1))).toBe(760 - 10);
  });

  it("turns softly into the children at either end the parent is not level with", () => {
    const lines = fan("p", { x: 0, y: 50 }, kids([0, 50, 100]));
    expect(lines.find((line) => line.to === "k0")!.d).toContain(" Q ");
    expect(lines.find((line) => line.to === "k1")!.d).toBe("M 50,50 L 100,50");
    expect(lines.find((line) => line.to === "k2")!.d).toContain(" Q ");
    const above = fan("p", { x: 0, y: -40 }, kids([0, 40]));
    expect(above.find((line) => line.to === null)!.d).toContain(" Q ");
  });

  it("draws the trunk as working only while nothing it leads to is drawn", () => {
    const reading: Kid[] = kids([0, 40]).map((kid) => ({ ...kid, state: "reading" }));
    expect(fan("p", { x: 0, y: 0 }, reading)[0]!.state).toBe("reading");
    const mixed: Kid[] = [{ ...reading[0]!, state: "refused" }, reading[1]!];
    expect(fan("p", { x: 0, y: 0 }, mixed)[0]!.state).toBe("reading");
    expect(fan("p", { x: 0, y: 0 }, kids([0, 40]))[0]!.state).toBe("drawn");
  });

  it("gives each child the whole way from the parent for when it is lit", () => {
    const lines = fan("p", { x: 0, y: 0 }, kids([0, 80]));
    const full = lines.find((line) => line.to === "k1")!.full!;
    expect(full.startsWith("M 0,0 ")).toBe(true);
    expect(full.endsWith("L 100,80")).toBe(true);
  });
});
