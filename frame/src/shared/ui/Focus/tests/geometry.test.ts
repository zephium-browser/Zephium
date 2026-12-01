import { expect, test } from "vitest";
import { focusFrame, keepClear } from "../geometry";

const desk = { left: 100, top: 60, width: 1200, height: 800 };

test("regular reads at the preferred size, centred and never nearer than 48 px to an edge", () => {
  expect(focusFrame(desk, { width: 720, height: 520 }, "regular")).toEqual({
    left: 340,
    top: 200,
    width: 720,
    height: 520,
  });
  expect(focusFrame(desk, { width: 5000, height: 5000 }, "regular")).toEqual({
    left: 148,
    top: 108,
    width: 1104,
    height: 704,
  });
});

test("large is the same view at the desk less 24 px, whatever the kind prefers", () => {
  expect(focusFrame(desk, { width: 400, height: 300 }, "large")).toEqual({
    left: 124,
    top: 84,
    width: 1152,
    height: 752,
  });
});

test("a hugging view is as tall as its content, between the shortest and its size", () => {
  const preferred = { width: 720, height: 520 };
  expect(focusFrame(desk, preferred, "regular", 311.2).height).toBe(312);
  expect(focusFrame(desk, preferred, "regular", 40).height).toBe(200);
  expect(focusFrame(desk, preferred, "regular", 4000).height).toBe(520);
  expect(focusFrame(desk, preferred, "large", 4000).height).toBe(752);
});

test("a desk smaller than the view's least size is filled, never overrun", () => {
  const small = { left: 0, top: 0, width: 240, height: 150 };
  expect(focusFrame(small, { width: 720, height: 520 }, "regular")).toEqual({
    left: 0,
    top: 0,
    width: 240,
    height: 150,
  });
});

test("the room keeps clear of chrome standing over the top and the foot, and ignores what is elsewhere", () => {
  const field = { left: 400, top: 60, right: 1000, bottom: 142 };
  const island = { left: 500, top: 800, right: 900, bottom: 852 };
  const sidebar = { left: 0, top: 0, right: 90, bottom: 900 };
  expect(keepClear(desk, [field, island, sidebar])).toEqual({
    left: 100,
    top: 142,
    width: 1200,
    height: 658,
  });
  expect(keepClear(desk, [])).toEqual(desk);
  const everything = { left: 0, top: 0, right: 2000, bottom: 2000 };
  expect(keepClear(desk, [everything]).height).toBe(0);
});
