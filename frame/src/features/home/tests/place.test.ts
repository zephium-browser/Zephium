import { describe, expect, it } from "vitest";
import { clearRoom, placeCard } from "../lib/map/place";
import { MAP } from "../lib/map/size";

const room = { x: 240, y: 100, width: 1200, height: 700 };
const node = (x: number, y: number) => ({ x, y, width: 184, height: 164 });
const { width, margin, gap } = MAP.card;

describe("hover card placement", () => {
  it("stands right of the node, top-aligned, where there is room", () => {
    const place = placeCard(node(400, 200), room, 300);
    expect(place).toMatchObject({ side: "right", x: 400 + 184 + gap, y: 200 });
  });

  it("flips left at the room's end", () => {
    const place = placeCard(node(1200, 200), room, 300);
    expect(place.side).toBe("left");
    expect(place.x).toBe(1200 - gap - width);
  });

  it("takes the roomier side and stays inside the room when neither fits", () => {
    const narrow = { x: 0, y: 0, width: 500, height: 600 };
    const place = placeCard(node(120, 40), narrow, 200);
    expect(place.x).toBeGreaterThanOrEqual(margin);
    expect(place.x + width).toBeLessThanOrEqual(narrow.width - margin);
  });

  it("never covers the left side, the field or the toolbar", () => {
    const low = placeCard(node(300, 760), room, 400);
    expect(low.x).toBeGreaterThanOrEqual(room.x + margin);
    expect(low.y + 400).toBeLessThanOrEqual(room.y + room.height - margin);
    const high = placeCard(node(300, 20), room, 400);
    expect(high.y).toBe(room.y + margin);
  });

  it("never grows past the room's height", () => {
    const short = { x: 0, y: 0, width: 1200, height: 300 };
    const place = placeCard(node(100, 50), short, 600);
    expect(place.maxHeight).toBe(300 - margin * 2);
    expect(place.y).toBe(margin);
  });

  it("stands clear of the next column instead of over it", () => {
    const row = (x: number, y: number) => ({ x, y, width: 256, height: 60 });
    const hovered = row(500, 200);
    const others = [row(200, 200), row(788, 200), row(788, 268), row(1076, 200)];
    const place = placeCard(hovered, { x: 0, y: 0, width: 1800, height: 900 }, 300, others);
    expect(place).toMatchObject({ side: "right", x: 1076 + 256 + gap, width });
  });

  it("narrows to a free side before it hides a node", () => {
    const row = (x: number, y: number) => ({ x, y, width: 256, height: 60 });
    const others = [row(300, 200), row(860, 200)];
    const place = placeCard(row(580, 200), { x: 0, y: 0, width: 1400, height: 900 }, 300, others);
    expect(place.side).toBe("right");
    expect(place.x).toBe(860 + 256 + gap);
    expect(place.width).toBe(1400 - margin - (860 + 256 + gap));
    expect(place.width).toBeGreaterThanOrEqual(MAP.card.least);
  });

  it("takes the side hiding least when none is free", () => {
    const row = (x: number, y: number) => ({ x, y, width: 256, height: 60 });
    const others = [row(0, 200), row(560, 200), row(560, 268), row(560, 336)];
    const place = placeCard(row(280, 200), { x: 0, y: 0, width: 840, height: 900 }, 300, others);
    expect(place.side).toBe("left");
  });
});

describe("hover card at the foot", () => {
  it("rises to stay above the island when its node is low", () => {
    const clear = clearRoom(room, [{ x: 500, y: 740, width: 400, height: 52 }]);
    const place = placeCard(node(400, 700), clear, 300);
    expect(place.y + Math.min(300, place.maxHeight)).toBeLessThanOrEqual(740 - margin);
  });

  it("shortens rather than run under it when the room is short", () => {
    const clear = clearRoom({ ...room, height: 300 }, [{ x: 500, y: 360, width: 400, height: 52 }]);
    const place = placeCard(node(400, 200), clear, 440);
    expect(place.y + place.maxHeight).toBeLessThanOrEqual(360 - margin);
  });
});

describe("clearRoom", () => {
  const room = { x: 0, y: 100, width: 1000, height: 700 };

  it("stops above the island at the foot", () => {
    const island = { x: 300, y: 740, width: 400, height: 52 };
    expect(clearRoom(room, [island])).toEqual({ x: 0, y: 100, width: 1000, height: 640 });
  });

  it("starts after a left side that stands over the desk", () => {
    const side = { x: -20, y: 0, width: 260, height: 900 };
    expect(clearRoom(room, [side])).toEqual({ x: 240, y: 100, width: 760, height: 700 });
  });

  it("cuts the top under a bar there, and ignores what does not meet it", () => {
    const band = { x: 200, y: 80, width: 600, height: 60 };
    const away = { x: 1200, y: 500, width: 100, height: 100 };
    const empty = { x: 400, y: 400, width: 0, height: 40 };
    expect(clearRoom(room, [band, away, empty])).toEqual({
      x: 0,
      y: 140,
      width: 1000,
      height: 660,
    });
  });

  it("never goes negative", () => {
    const wall = { x: -10, y: 90, width: 1100, height: 800 };
    const left = clearRoom(room, [wall]);
    expect(left.width).toBe(0);
    expect(left.height).toBe(700);
  });
});
