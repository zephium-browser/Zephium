import { describe, expect, it } from "vitest";
import type { Rect, Viewport } from "$shared/canvas";
import type { HomeModel } from "$domain/home";
import { deskDays } from "../lib/desk-days";
import { layout, type Laid } from "../lib/layout";
import { EDGE, frameRestoredCards, keepInView, settle, type Room } from "../lib/view";
import * as fixture from "./fixtures";

const inset = { top: 72, bottom: 28 };
const lay = (model: HomeModel, lead: string): Laid =>
  layout(deskDays(model), model.today.key, {
    expanded: new Set(),
    shown: new Set(),
    open: [lead],
    lead,
    marked: null,
  });
const above = (desk: Laid, box: Rect) =>
  desk.nodes
    .filter((node) => node.kind !== "lines" && node.box.y + node.box.height <= box.y)
    .map((node) => node.box);
const onScreen = (box: Rect, view: Viewport) => ({
  left: box.x * view.zoom + view.x,
  top: box.y * view.zoom + view.y,
  right: (box.x + box.width) * view.zoom + view.x,
  bottom: (box.y + box.height) * view.zoom + view.y,
});
const inSight = (box: Rect, view: Viewport, room: Room) => {
  const at = onScreen(box, view);
  return (
    at.left >= EDGE / 2 - 0.01 &&
    at.right <= room.width - EDGE / 2 + 0.01 &&
    at.top >= room.top + EDGE / 4 - 0.01 &&
    at.bottom <= room.height - room.bottom - EDGE / 4 + 0.01
  );
};

const WIDTHS = [420, 560, 700, 820, 900, 1016, 1280, 1700];
const HEIGHTS = [452, 600, 795, 1100];
describe("a search in front", () => {
  it("keeps a search's words in sight at every window size", () => {
    for (const model of [fixture.home([fixture.large()]), fixture.today(), fixture.busy()]) {
      const lead = model.today.entries[0]!.id;
      for (const width of WIDTHS)
        for (const height of HEIGHTS) {
          const room = { width, height, ...inset };
          const desk = lay(model, lead);
          const lane = desk.lanes[lead]!;
          const view = settle(room, lane, above(desk, lane.reach));
          expect(inSight(lane.head, view, room), `${lead} ${width}×${height}`).toBe(true);
        }
    }
  });
});

describe("keeping a head in sight", () => {
  const room = { width: 800, height: 600, ...inset };
  const head = { x: 0, y: 0, width: 200, height: 80 };

  it("leaves a view with the head in sight as it is", () => {
    const view = { x: 100, y: 200, zoom: 1 };
    expect(keepInView(view, head, room)).toBe(view);
  });

  it("brings a head out from under the field and in from the right", () => {
    expect(keepInView({ x: 700, y: 10, zoom: 1 }, head, room)).toEqual({
      x: 800 - EDGE / 2 - 200,
      y: inset.top + EDGE / 4,
      zoom: 1,
    });
  });

  it("puts the words first where a head is wider than the room", () => {
    const wide = { ...head, width: 2000 };
    expect(keepInView({ x: -500, y: 200, zoom: 1 }, wide, room).x).toBe(EDGE / 2);
  });
});

it("frames restored card bounds without changing their canvas coordinates", () => {
  const room = { width: 800, height: 600, ...inset };
  const table = { x: 168, y: -248, width: 448, height: 196 };
  const note = { x: 0, y: 120, width: 320, height: 168 };
  const all = {
    x: 0,
    y: table.y,
    width: table.x + table.width,
    height: note.y + note.height - table.y,
  };
  const view = { x: 48, y: 100, zoom: 1 };
  expect(inSight(table, view, room)).toBe(false);
  const restored = frameRestoredCards(view, all, table, room);
  expect(inSight(table, restored, room)).toBe(true);
  expect(inSight(note, restored, room)).toBe(true);

  const far = frameRestoredCards(view, { ...all, height: 100_000 }, table, room);
  expect(inSight(table, far, room)).toBe(true);
  expect(far.zoom).toBe(view.zoom);
});
