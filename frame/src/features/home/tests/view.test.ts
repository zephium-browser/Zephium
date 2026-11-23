import { expect, test } from "vitest";
import { clearOfTop } from "../lib/view";

const lead = { x: 0, y: 400, width: 200, height: 100 };
const page = { x: 600, y: 160, width: 168, height: 143 };

test("a neighbour the top edge would cut goes out of sight when the lead can rise", () => {
  // The neighbour ends 10 px below the edge; the lead stands at 107.
  const view = { x: 48, y: -293, zoom: 1 };
  expect(clearOfTop(view, lead, [page], 52)).toEqual({ x: 48, y: -303, zoom: 1 });
});

test("it comes whole into sight when rising would put the lead under the window's band", () => {
  const view = { x: 48, y: -293, zoom: 1 };
  expect(clearOfTop(view, lead, [page], 100)).toEqual({ x: 48, y: -160, zoom: 1 });
});

test("a view with nothing cut is left as it is, at any zoom", () => {
  const view = { x: 0, y: -400, zoom: 0.5 };
  expect(clearOfTop(view, lead, [page], 40)).toBe(view);
  const zoomed = { x: 0, y: -100, zoom: 0.5 };
  // At half size the neighbour spans -20 to 51.5 on screen: it goes, the lead stands at 48.5.
  expect(clearOfTop(zoomed, lead, [page], 40).y).toBeCloseTo(-151.5);
  expect(clearOfTop(view, lead, [], 40)).toBe(view);
});
