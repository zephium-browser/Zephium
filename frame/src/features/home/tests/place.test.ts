import { describe, expect, it } from "vitest";
import { placeCard } from "../lib/map/place";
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
});
