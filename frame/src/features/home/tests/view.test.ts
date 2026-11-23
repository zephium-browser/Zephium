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

test("a neighbour below the window top but cut by the inset goes fully offscreen", () => {
  const view = { x: 48, y: -140, zoom: 1 };
  // The neighbour starts at 20, within the 72 px band, and ends at 163.
  expect(clearOfTop(view, lead, [page], 90, 72)).toEqual({ ...view, y: -303 });
  expect(clearOfTop(view, lead, [page], 90, 20)).toBe(view);
});

test("when the lead cannot rise, the highest cut neighbour starts at the inset", () => {
  const view = { x: 48, y: -75, zoom: 0.5 };
  const higher = { ...page, y: 100 };
  // At this zoom the neighbours start at 5 and -25. The lead would cross the floor.
  expect(clearOfTop(view, lead, [page, higher], 100, 72)).toEqual({ ...view, y: 22 });
});

test("bringing cut neighbours down also clears the hidden neighbours it reveals", () => {
  const view = { x: 48, y: -200, zoom: 0.5 };
  const head = { ...lead, y: 600 };
  const cut = { ...page, y: 440, height: 20 };
  const hidden = { ...page, y: 340, height: 40 };
  const higher = { ...page, y: 240, height: 40 };
  const staysHidden = { ...page, y: 120, height: 40 };
  const above = [higher, cut, staysHidden, hidden];

  const cleared = clearOfTop(view, head, above, 100, 40);
  expect(cleared).toEqual({ ...view, y: -80 });
  expect(clearOfTop(cleared, head, above, 100, 40)).toBe(cleared);
});
