import { describe, expect, it } from "vitest";
import { fromSnapshot, loadMaps, type MapSearch } from "$domain/home";
import type { MapDestination } from "$shared/ipc/bindings";
import { snapshot } from "$shared/testing/home-wire";
import { dest, mapSearchWire, TIDES } from "$shared/testing/map-wire";
import { CARD, IDLE, inCorridor, step, type CardState } from "../lib/map/card";
import { FOLD_AFTER_MS, folds } from "../lib/map/fold";
import { mapKeys } from "../lib/map/keys";
import { mapLayout, type MapLaid } from "../lib/map/layout";
import { MAP } from "../lib/map/size";
import { Births, rowsFor, stations } from "../lib/map/stations";

(await loadMaps()).start();

const map = (list: MapDestination[], shape: Parameters<typeof mapSearchWire>[0] = {}) =>
  fromSnapshot(snapshot([mapSearchWire({ list, ...shape })])).today.entries[0] as MapSearch;
const NONE = new Set<string>();
const boxes = (laid: MapLaid) =>
  new Map(laid.pieces.map((piece) => [piece.stop, { x: piece.box.x, y: piece.box.y }]));
const many = (count: number) => Array.from({ length: count }, (_, n) => dest(`p${n}`, n));

describe("map rows", () => {
  it("chooses rows from the room the map is born in", () => {
    expect(rowsFor(3000, 12, false, false)).toBe(3);
    expect(rowsFor(900, 12, false, false)).toBe(5);
    expect(rowsFor(1400, 12, true, false)).toBeGreaterThanOrEqual(3);
  });

  it("never draws empty rows for a short finished map", () => {
    expect(rowsFor(1600, 2, false, false)).toBe(2);
    expect(rowsFor(1600, 2, false, true)).toBe(3);
  });
});

describe("map stations", () => {
  it("gathers videos and discussions into stations of their own, captioned once", () => {
    const list = [
      ...many(2),
      dest("v1", 2, { kind: "video" }),
      dest("v2", 3, { kind: "video" }),
      dest("v3", 4, { kind: "video" }),
      dest("v4", 5, { kind: "video" }),
      dest("r1", 6, { kind: "discussion" }),
    ];
    const laid = stations(list, 3);
    expect(laid.map((one) => [one.kind, one.caption, one.members])).toEqual([
      ["general", false, ["p0", "p1"]],
      ["video", true, ["v1", "v2", "v3"]],
      ["video", false, ["v4"]],
      ["discussion", true, ["r1"]],
    ]);
  });
});

describe("map layout", () => {
  it("reserves the lead beside the root and fills stations after it", () => {
    const laid = mapLayout(map(TIDES), { rows: 3 }, NONE);
    const lead = laid.pieces.find((piece) => piece.kind === "destination" && piece.lead)!;
    expect(lead.box.width).toBe(MAP.lead.width);
    expect(lead.box.x).toBe(MAP.root.width + MAP.stationGap + MAP.spine);
    const subs = laid.pieces.filter((piece) => piece.kind === "sub");
    expect(subs).toHaveLength(3);
    expect(laid.columns.map((one) => one.kind)).toEqual([
      "lead",
      "leadSubs",
      "station",
      "station",
      "station",
      "station",
    ]);
  });

  it("keeps every slot when more destinations join the end", () => {
    const before = boxes(mapLayout(map(many(5), { live: true, more: true }), { rows: 3 }, NONE));
    const after = boxes(mapLayout(map(many(11)), { rows: 3 }, NONE));
    for (const [stop, at] of before) expect(after.get(stop)).toEqual(at);
  });

  it("keeps every slot after the view is resized, rows being fixed at birth", () => {
    const search = map(many(9));
    const born = { rows: rowsFor(1600, 9, false, false) };
    const first = boxes(mapLayout(search, born, NONE));
    rowsFor(700, 9, false, false);
    expect(boxes(mapLayout(search, born, NONE))).toEqual(first);
  });

  it("opens subpages beside their station and pushes later stations right", () => {
    const list = [
      dest("a", 0, {
        subpages: [
          { id: "x", label: "Pricing" },
          { id: "y", label: "Docs" },
        ],
      }),
      ...many(5).map((one, n) => ({ ...one, rank: n + 1 })),
    ];
    const search = map(list);
    const closed = mapLayout(search, { rows: 3 }, NONE);
    const open = mapLayout(search, { rows: 3 }, new Set([`${search.id}/a`]));
    const later = (laid: MapLaid) => laid.pieces.find((piece) => piece.stop.endsWith("/p4"))!.box.x;
    expect(later(open) - later(closed)).toBe(MAP.spine + MAP.sub.width + MAP.stationGap);
    expect(open.pieces.filter((piece) => piece.kind === "sub")).toHaveLength(2);
  });

  it("draws the reading stub before anything is named", () => {
    const laid = mapLayout(map([], { reading: true, live: true }), { rows: 0 }, NONE);
    expect(laid.stub).not.toBeNull();
    expect(laid.width).toBe(MAP.root.width + MAP.stub);
  });

  it("stands the reading root on the trunk its rows will be born round", () => {
    const rows = rowsFor(1600, 12, false, true);
    const reading = mapLayout(map([], { reading: true, live: true }), { rows }, NONE);
    const born = mapLayout(map(many(12)), { rows }, NONE);
    expect(reading.trunk).toBe(born.trunk);
    expect(reading.root.y).toBe(born.root.y);
    expect(reading.stub!.y).toBe(reading.trunk);
  });

  it("predicts a reading map's rows before anything is named", () => {
    const births = new Births();
    const reading = map([], { reading: true, live: true });
    expect(births.of(reading, 1600).rows).toBe(rowsFor(1600, 12, false, true));
    expect(births.of(map([]), 1600).rows).toBe(0);
  });

  it("lays out twenty destinations in well under a millisecond", () => {
    const search = map(many(20));
    const runs = 200;
    const start = performance.now();
    for (let n = 0; n < runs; n++) mapLayout(search, { rows: 4 }, NONE);
    const each = (performance.now() - start) / runs;
    expect(each).toBeLessThan(1);
  });
});

describe("map keys", () => {
  const search = map(TIDES);
  const laid = mapLayout(search, { rows: 3 }, NONE);
  const keys = mapKeys(laid);
  const d = (id: string) => `d:${search.id}/${id}`;

  it("goes from the root into the lead and back", () => {
    expect(keys.get(`s:${search.id}`)).toEqual({ right: d("noaa") });
    expect(keys.get(d("noaa"))?.left).toBe(`s:${search.id}`);
  });

  it("goes from the lead into its subpages and on to the next station", () => {
    const sub = keys.get(d("noaa"))!.right!;
    expect(sub).toMatch(/^u:/u);
    const moves = keys.get(sub)!;
    expect(moves.left).toBe(d("noaa"));
    expect([d("britannica"), d("khan"), d("nasa")]).toContain(moves.right);
    expect(moves.down).toBeDefined();
  });

  it("moves up and down a station and across to the nearest row", () => {
    expect(keys.get(d("britannica"))).toMatchObject({ down: d("khan") });
    expect(keys.get(d("khan"))).toMatchObject({ up: d("britannica") });
    const across = keys.get(d("khan"))!.right!;
    expect(laid.pieces.find((piece) => piece.stop === across)!.box.y).toBe(
      laid.pieces.find((piece) => piece.stop === d("khan"))!.box.y,
    );
  });

  it("goes home to the first destination and end to the last drawn", () => {
    const last = laid.columns
      .filter((one) => one.kind === "station")
      .at(-1)!
      .stops.at(-1);
    expect(keys.get(d("reddit"))).toMatchObject({ home: d("noaa"), end: last });
  });

  it("names every stop it moves to", () => {
    const stops = new Set([laid.head, ...laid.pieces.map((piece) => piece.stop)]);
    for (const moves of keys.values())
      for (const to of Object.values(moves)) expect(stops.has(to)).toBe(true);
  });
});

describe("hover card timing", () => {
  const at = (state: CardState, ...events: [Parameters<typeof step>[1], number][]) =>
    events.reduce((held, [event, time]) => step(held, event, time), state);

  it("shows after the pointer rests, not before", () => {
    const resting = at(IDLE, [{ kind: "enter", node: "a" }, 0]);
    expect(step(resting, { kind: "tick" }, CARD.rest - 1).mode).toBe("resting");
    expect(step(resting, { kind: "tick" }, CARD.rest)).toMatchObject({ mode: "shown", node: "a" });
  });

  it("forgets a rest the pointer left early", () => {
    expect(
      at(IDLE, [{ kind: "enter", node: "a" }, 0], [{ kind: "leave", node: "a" }, 100]).mode,
    ).toBe("idle");
  });

  it("moves at once to the next node while warm", () => {
    const shown = at(IDLE, [{ kind: "enter", node: "a" }, 0], [{ kind: "tick" }, CARD.rest]);
    expect(step(shown, { kind: "enter", node: "b" }, 400)).toMatchObject({
      mode: "shown",
      node: "b",
    });
    const gone = at(
      shown,
      [{ kind: "leave", node: "a" }, 400],
      [{ kind: "tick" }, 400 + CARD.leave],
    );
    expect(gone.mode).toBe("idle");
    expect(step(gone, { kind: "enter", node: "c" }, 400 + CARD.leave + CARD.warm - 1).mode).toBe(
      "shown",
    );
    expect(step(gone, { kind: "enter", node: "c" }, 400 + CARD.leave + CARD.warm).mode).toBe(
      "resting",
    );
  });

  it("stays while the pointer is in the card and goes after both are left", () => {
    let state = at(IDLE, [{ kind: "enter", node: "a" }, 0], [{ kind: "tick" }, CARD.rest]);
    state = at(state, [{ kind: "leave", node: "a" }, 400], [{ kind: "card", inside: true }, 450]);
    expect(step(state, { kind: "tick" }, 2000).mode).toBe("shown");
    state = step(state, { kind: "card", inside: false }, 2000);
    expect(step(state, { kind: "tick" }, 2000 + CARD.leave).mode).toBe("idle");
  });

  it("keeps the card while the pointer crosses the corridor toward it", () => {
    const card = { x: 300, y: 0, width: 320, height: 400 };
    expect(inCorridor({ x: 200, y: 100 }, { x: 260, y: 120 }, card)).toBe(true);
    expect(inCorridor({ x: 200, y: 100 }, { x: 150, y: 120 }, card)).toBe(false);
    let state = at(IDLE, [{ kind: "enter", node: "a" }, 0], [{ kind: "tick" }, CARD.rest]);
    state = step(state, { kind: "leave", node: "a", at: { x: 200, y: 100 } }, 400);
    state = step(state, { kind: "move", at: { x: 260, y: 120 }, card }, 550);
    expect(step(state, { kind: "tick" }, 400 + CARD.leave).mode).toBe("leaving");
  });
});

describe("map fold rule", () => {
  const base = { folded: false, touched: 0, newer: null, opened: 10, held: false };

  it("folds once a newer search starts after it was touched", () => {
    expect(folds({ ...base, newer: 5 })).toBe(true);
    expect(folds({ ...base, touched: 6, newer: 5 })).toBe(false);
  });

  it("folds when the desk opens long after it was touched", () => {
    expect(folds({ ...base, opened: FOLD_AFTER_MS })).toBe(false);
    expect(folds({ ...base, opened: FOLD_AFTER_MS + 1 })).toBe(true);
  });

  it("never folds what is in the person's hand, and stays folded once folded", () => {
    expect(folds({ ...base, newer: 5, held: true })).toBe(false);
    expect(folds({ ...base, folded: true, held: true })).toBe(true);
  });
});
