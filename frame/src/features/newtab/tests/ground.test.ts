import { describe, expect, it } from "vitest";
import {
  groundPath,
  notchShape,
  notchWidth,
  roundedRect,
  tabShape,
  type Notch,
} from "../lib/ground";

const NOTCH: Notch = { width: 600, height: 64, radius: 20, flare: 12 };

const CONTOUR = [
  "A12 12 0 0 1 200 12",
  "V44",
  "A20 20 0 0 0 220 64",
  "H780",
  "A20 20 0 0 0 800 44",
  "V12",
  "A12 12 0 0 1 812 0",
].join("");

describe("groundPath", () => {
  it("centres the notch on the top edge with rounded corners and flared feet", () => {
    expect(groundPath(1000, 800, NOTCH)).toBe(`M0 0H188${CONTOUR}H1000V800H0Z`);
  });

  it("cuts each opening through the ground as its own subpath", () => {
    const opening = roundedRect(100, 300, 200, 100, 16);
    expect(groundPath(1000, 800, NOTCH, [opening])).toBe(
      `M0 0H188${CONTOUR}H1000V800H0Z${opening}`,
    );
  });

  it("narrows the notch to leave ground on either side", () => {
    expect(notchWidth(400, NOTCH)).toBe(360);
    expect(groundPath(400, 800, NOTCH)).toContain("H8A12 12 0 0 1 20 12");
  });

  it("leaves the notch out where the page has no room for it", () => {
    expect(groundPath(50, 800, NOTCH)).toBe("M0 0H50V800H0Z");
    expect(groundPath(1000, 40, NOTCH)).toBe("M0 0H1000V40H0Z");
  });

  it("raises a second notch into the foot, the top one turned half round", () => {
    const foot: Notch = { width: 300, height: 48, radius: 16, flare: 12 };
    expect(groundPath(1000, 800, NOTCH, [], foot)).toBe(
      `M0 0H188${CONTOUR}H1000V800` +
        "H662A12 12 0 0 1 650 788V768A16 16 0 0 0 634 752H366A16 16 0 0 0 350 768V788A12 12 0 0 1 338 800" +
        "H0Z",
    );
    expect(groundPath(1000, 30, NOTCH, [], foot)).toBe("M0 0H1000V30H0Z");
  });

  it("shifts the tool notch toward either side while keeping its flares within the desk", () => {
    const foot = { width: 300, height: 48, radius: 16, flare: 12 };
    expect(groundPath(1000, 800, NOTCH, [], { ...foot, center: 600 })).toContain("V800H762A12");
    expect(groundPath(1000, 800, NOTCH, [], { ...foot, center: 400 })).toContain("V800H562A12");
    expect(groundPath(1000, 800, NOTCH, [], { ...foot, center: 1000 })).toContain("V800H992A12");
  });

  it("draws nothing before the page has a size", () => {
    expect(groundPath(0, 0, NOTCH)).toBe("");
  });
});

describe("notchShape", () => {
  it("closes the notch along the top edge", () => {
    expect(notchShape(1000, 800, NOTCH)).toBe(`M188 0${CONTOUR}Z`);
  });

  it("is empty where the ground has no notch", () => {
    expect(notchShape(50, 800, NOTCH)).toBe("");
  });
});

describe("roundedRect", () => {
  it("rounds each corner, never past half the shorter side", () => {
    expect(roundedRect(10, 20, 100, 40, 16)).toBe(
      "M26 20H94A16 16 0 0 1 110 36V44A16 16 0 0 1 94 60H26A16 16 0 0 1 10 44V36A16 16 0 0 1 26 20Z",
    );
    expect(roundedRect(0, 0, 40, 20, 99)).toContain("A10 10");
  });
});

describe("the notch's tab", () => {
  const tab = { width: 168, height: 30, radius: 12, fillet: 10 };

  it("hangs from the middle of the notch's foot, joined by inner curves", () => {
    const path = groundPath(1000, 800, { ...NOTCH, tab });
    expect(path).toContain(
      "A20 20 0 0 0 220 64H406A10 10 0 0 1 416 74V82A12 12 0 0 0 428 94H572A12 12 0 0 0 584 82V74A10 10 0 0 1 594 64H780",
    );
  });

  it("is the same outline alone, shut along the notch's foot", () => {
    expect(tabShape(1000, 800, { ...NOTCH, tab })).toBe(
      "M406 64A10 10 0 0 1 416 74V82A12 12 0 0 0 428 94H572A12 12 0 0 0 584 82V74A10 10 0 0 1 594 64Z",
    );
  });

  it("never reaches past the notch's own corners", () => {
    const wide = groundPath(1000, 800, { ...NOTCH, tab: { ...tab, width: 2000 } });
    expect(wide).toContain("A20 20 0 0 0 220 64H220A10 10 0 0 1 230 74");
    expect(wide).toContain("A10 10 0 0 1 780 64H780");
  });

  it("is left out without a tab", () => {
    expect(tabShape(1000, 800, NOTCH)).toBe("");
  });
});
