import { describe, expect, it } from "vitest";
import { calculate } from "../lib/calculator";

const value = (query: string) => calculate(query, "en-US")?.value ?? null;

describe("launcher calculator", () => {
  it("follows precedence, grouping and powers", () => {
    expect(value("2+2*3")).toBe(8);
    expect(value("(2+2)*3")).toBe(12);
    expect(value("2^3^2")).toBe(512);
    expect(value("-2^2")).toBe(-4);
    expect(value("10 ÷ 4 × 2")).toBe(5);
    expect(value("3(4+5)")).toBe(27);
    expect(value("2(3)")).toBe(6);
    expect(value("(2)(3)")).toBe(6);
  });

  it("reads percentages, decimal commas, functions and constants", () => {
    expect(value("15% * 80")).toBe(12);
    expect(value("80 + 15%")).toBe(92);
    expect(value("80 + 2 * 10%")).toBe(96);
    expect(value("200 - 10%")).toBe(180);
    expect(value("1,5 + 1")).toBe(2.5);
    expect(value("sqrt(16) + abs(-2)")).toBe(6);
    expect(value("2pi")).toBeCloseTo(6.283185307, 8);
    expect(value("round(2.5)")).toBe(3);
    expect(value("12*3=")).toBe(36);
  });

  it("looks up only its own functions and constants", () => {
    // The tables are object literals: inherited Object.prototype members
    // such as "constructor" are not arithmetic.
    expect(calculate("constructor(4) + 1")).toBeNull();
    expect(calculate("constructor(4)%")).toBeNull();
    expect(calculate("2 * constructor(3)")).toBeNull();
  });

  it("keeps relative percentages through redundant grouping", () => {
    expect(value("80 + (15%)")).toBe(92);
    expect(value("200 - ((10%))")).toBe(180);
    expect(value("80 + -(15%)")).toBe(68);
    expect(value("80 + (0.15)")).toBe(80.15);
    expect(value("80 + (15%) * 2")).toBe(80.3);
  });

  it("uses a relative percentage only when it applies to the whole grouped operand", () => {
    expect(value("80 + (5 + 10%)")).toBe(85.5);
    expect(value("80 + (2 * 10%)")).toBe(80.2);
    expect(value("80 + ((5 + 5)%)")).toBe(88);
    expect(value("80 + (sqrt(100)%)")).toBe(88);
    expect(value("80 + (pi(10)%)")).toBeCloseTo(80 + Math.PI / 10, 8);
  });

  it("answers arithmetic made only of constants and functions", () => {
    expect(value("cos(pi)")).toBe(-1);
    expect(value("sqrt(pi)")).toBeCloseTo(Math.sqrt(Math.PI), 8);
    expect(value("pi*pi")).toBeCloseTo(Math.PI * Math.PI, 8);
  });

  it("hides binary noise and groups the answer for reading", () => {
    expect(value("0.1+0.2")).toBe(0.3);
    expect(calculate("1200*1000", "en-US")?.text).toBe("1,200,000");
  });

  it("shows a tiny answer instead of rounding it to zero", () => {
    // Ten fraction places answered this with "0", while Enter copied
    // 1e-11: the row disagreed with itself about its own answer.
    expect(calculate("1/100000000000", "en-US")?.text).toBe("0.00000000001");
    expect(calculate("-1/100000000000", "en-US")?.text).toBe("-0.00000000001");
    // A value that still fits in ten fraction places keeps the same form.
    expect(calculate("1/10000000000", "en-US")?.text).toBe("0.0000000001");
  });

  it("keeps the digits a large answer carries", () => {
    // Twelve significant digits answered 1099511627780 for an exact sum.
    expect(value("2^40 + 1")).toBe(1099511627777);
    expect(value("1234567890123 + 1")).toBe(1234567890124);
    expect(value("1000000000000000 + 1")).toBe(1000000000000001);
    // A large answer keeps its fraction too.
    expect(value("1e12 + 1/3")).toBeCloseTo(1e12 + 1 / 3, 3);
    // Binary noise still settles.
    expect(value("0.1 + 0.2")).toBe(0.3);
  });

  it("leaves everything that is not arithmetic to search", () => {
    for (const query of [
      "",
      "2024",
      "-5",
      "(2)",
      "e",
      "rust",
      "5 apples + 2",
      "notion.so",
      "localhost:3000",
      "1/0",
      "(2+3",
      "sqrt 4",
    ]) {
      expect(calculate(query), query).toBeNull();
    }
  });
});
