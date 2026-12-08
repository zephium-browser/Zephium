import { describe, expect, it, onTestFinished, vi } from "vitest";
import { fromSnapshot, loadMaps, type MapSearch } from "$domain/home";
import type { MapDestination } from "$shared/ipc/bindings";
import { snapshot } from "$shared/testing/home-wire";
import { dest, glanced, mapSearchWire, TIDES } from "$shared/testing/map-wire";
import { CARD, IDLE, inCorridor, step, type CardState } from "../lib/map/card";
import { FOLD_AFTER_MS, folds, touch, touchedAt } from "../lib/map/fold";
import { MapHost } from "../lib/map/host.svelte";
import { mapKeys } from "../lib/map/keys";
import { mapKey } from "../lib/map/keyboard";
import { mapLayout, type MapLaid } from "../lib/map/layout";
import { restKey, rootFace } from "../lib/map/root";
import { EXTENDS_TO, LEAD_SUBS, MAP, PITCH, WIDE } from "../lib/map/size";
import { layout } from "../lib/layout";
import { Births, branchOf, gather } from "../lib/map/branches";

const domain = await loadMaps();
domain.start();

const map = (list: MapDestination[], shape: Parameters<typeof mapSearchWire>[0] = {}) =>
  fromSnapshot(snapshot([mapSearchWire({ list, ...shape })])).today.entries[0] as MapSearch;
const NONE = new Set<string>();
/** Every destination shown, none waiting behind More. */
const ALL = (search: MapSearch) => new Set([restKey(search.id)]);
const boxes = (laid: MapLaid) =>
  new Map(laid.pieces.map((piece) => [piece.stop, { x: piece.box.x, y: piece.box.y }]));
const many = (count: number) => Array.from({ length: count }, (_, n) => dest(`p${n}`, n));

const PICTURE = "zephium-preview://localhost/home/a/b/c?v=1";
const pictured = (search: MapSearch, ...ids: string[]): MapSearch => ({
  ...search,
  destinations: search.destinations.map((one) =>
    ids.includes(one.id) ? { ...one, picture: PICTURE } : one,
  ),
});
const BORN = { trunk: 0 };
const destinationsOf = (laid: MapLaid) =>
  laid.pieces.filter((piece) => piece.kind === "destination");
const SHOPPING = [
  dest("serious", 0, { title: "The 7 Best Espresso Grinders of 2026, Tested" }),
  dest("chronicler", 1, { title: "6 Espresso Grinders Tested & Compared" }),
  dest("amazon", 2, { title: "Amazon.com: Coffee Grinders", host: "www.amazon.com" }),
  dest("verge", 3, { title: "The portable espresso grinder", kind: "article" }),
  dest("yt", 4, { title: "Grinder shootout", host: "www.youtube.com" }),
  dest("ikea", 5, { title: "Coffee grinders", host: "www.ikea.com" }),
  dest("forum", 6, { title: "Which grinder?", host: "www.reddit.com" }),
  dest("crawford", 7, { title: "Crawford Espresso | Machines" }),
];

describe("map branches", () => {
  it("names a branch from what the results page said, never from a later glance", () => {
    const kinds = map(SHOPPING).destinations.map((one) => [one.id, branchOf(one)]);
    expect(Object.fromEntries(kinds)).toEqual({
      serious: "reviews",
      chronicler: "reviews",
      amazon: "shops",
      verge: "reviews",
      yt: "videos",
      ikea: "shops",
      forum: "discussions",
      crawford: "pages",
    });
    const read = map(SHOPPING, { glances: [glanced(7, "crawford", { kind: "product" })] });
    expect(branchOf(read.destinations.find((one) => one.id === "crawford")!)).toBe("pages");
  });

  it("keeps a publication's page about a price a review; only a shop or a product sells", () => {
    const of = (title: string, more: Partial<Parameters<typeof dest>[2]> = {}) =>
      branchOf(map([dest("one", 0, { title, ...more })]).destinations[0]!);
    expect(
      of("The tech blogger's portable espresso grinder of choice is on sale", {
        host: "www.theverge.com",
      }),
    ).toBe("reviews");
    expect(of("Replace your boring desk for 40% off", { host: "www.msn.com" })).toBe("reviews");
    expect(of("Grinder X200 review", { kind: "product" })).toBe("reviews");
    expect(of("Grinder X200", { kind: "product" })).toBe("shops");
    expect(of("Best grinders on sale", { host: "www.amazon.com" })).toBe("shops");
    expect(of("Espresso Machines | Official Store")).toBe("shops");
  });

  it("orders branches by the best rank inside them, each in rank order, lone ones gathered", () => {
    const gathered = gather(map(SHOPPING).destinations, null);
    expect(gathered.map((one) => [one.kind, one.members.map((member) => member.id)])).toEqual([
      ["reviews", ["serious", "chronicler", "verge"]],
      ["shops", ["amazon", "ikea"]],
      ["pages", ["yt", "forum", "crawford"]],
    ]);
    const fewer = gather(map(SHOPPING.slice(0, 6)).destinations, null);
    expect(fewer.map((one) => one.kind)).toEqual(["reviews", "shops", "videos"]);
  });

  it("puts the lead first and gathers lone destinations once the branches are many", () => {
    const search = map(TIDES);
    const gathered = gather(search.destinations, search.lead);
    expect(gathered.map((one) => one.kind)).toEqual(["official", "pages", "videos"]);
    expect(gathered[1]!.members.map((one) => one.id)).toEqual([
      "britannica",
      "khan",
      "reddit",
      "nasa",
      "wiki",
    ]);
  });

  it("keeps a small search, or one of a single kind, as one branch", () => {
    expect(gather(map(SHOPPING.slice(0, 4)).destinations, null)).toHaveLength(1);
    expect(gather(map(SHOPPING.slice(0, 4)).destinations, null)[0]!.kind).toBe("pages");
    const reviews = gather(map(many(9)).destinations, null);
    expect(reviews.map((one) => one.kind)).toEqual(["pages"]);
  });
});

describe("map layout", () => {
  it("centres the branches on the trunk, each under its label", () => {
    const laid = mapLayout(map(SHOPPING), BORN, NONE, { wide: false, tall: 600 });
    const top = Math.min(...laid.branches.map((one) => one.label.y));
    const bottom = Math.max(
      ...laid.pieces.map((piece) => piece.box.y + piece.box.height),
      laid.rest ? laid.rest.box.y + laid.rest.box.height : -Infinity,
    );
    expect(Math.abs(laid.trunk - (top + bottom) / 2)).toBeLessThan(1);
    expect(laid.root.y + laid.root.height / 2).toBe(laid.trunk);
    for (const branch of laid.branches) {
      const first = laid.pieces.find((piece) => piece.stop === branch.stops[0])!;
      expect(branch.label.y + branch.label.height).toBeLessThanOrEqual(first.box.y);
      expect(branch.label.x).toBe(first.box.x);
    }
    expect(laid.rest?.count).toBe(SHOPPING.length - destinationsOf(laid).length);
    // One fork off the root feeds every branch and the rest: no separate trunk to overdraw.
    expect(laid.paths.map((one) => one.id)).toEqual([
      ...laid.branches.map((_, n) => `branch-${n}`),
      "rest",
    ]);
    expect(laid.paths.some((one) => one.d.startsWith(`M ${MAP.root.width},${laid.trunk}`))).toBe(
      true,
    );
    expect(laid.paths.map((one) => one.d).join(" ")).not.toContain("C");
  });

  it("stands a branch's lead as a tile only where it has a real picture", () => {
    const plain = destinationsOf(mapLayout(map(SHOPPING), BORN, ALL(map(SHOPPING))));
    expect(plain.every((piece) => piece.kind === "destination" && piece.form === "row")).toBe(true);
    const search = pictured(map(SHOPPING), "serious", "chronicler", "amazon");
    const laid = mapLayout(search, BORN, ALL(search));
    const forms = Object.fromEntries(
      destinationsOf(laid).map((piece) => [
        piece.kind === "destination" ? piece.destination.id : "",
        piece.kind === "destination" ? piece.form : "",
      ]),
    );
    // One tile a branch, and a branch of two keeps its rows.
    expect(forms).toMatchObject({ serious: "tile", chronicler: "row", amazon: "row" });
    const other = pictured(map(SHOPPING), "chronicler");
    const second = mapLayout(other, BORN, ALL(other));
    expect(second.branches[0]!.stops[0]).toBe(`d:${second.head.slice(2)}/chronicler`);
    expect(
      destinationsOf(second).find((piece) => piece.stop === second.branches[0]!.stops[0]),
    ).toMatchObject({ form: "tile" });
  });

  it("fills a branch's columns two rows deep, the next column to the right", () => {
    const search = map(SHOPPING);
    const laid = mapLayout(search, BORN, ALL(search));
    const reviews = laid.columns.filter((one) => one.kind === "items" && one.branch === 0);
    expect(reviews.map((one) => one.stops.length)).toEqual([2, 1]);
    expect(reviews[1]!.box.x).toBe(reviews[0]!.box.x + PITCH.row);
    // A list of one kind has nothing below it, so it stands three deep.
    const list = map(many(7));
    const columns = mapLayout(list, BORN, ALL(list)).columns.filter((one) => one.kind === "items");
    expect(columns.map((one) => one.stops.length)).toEqual([3, 3, 1]);
  });

  it("shows a dozen pages at 1280 by 803 and more on a wide window, the rest behind More", () => {
    const kinds = [
      { host: "www.nvidia.co.uk", title: "Drivers - Download NVIDIA Drivers" },
      { host: "en.wikipedia.org", title: "Nvidia - Wikipedia" },
      { host: "www.theverge.com", title: "Nvidia's new chips, tested", kind: "article" as const },
      { host: "www.youtube.com", title: "Nvidia keynote in 12 minutes" },
      { host: "www.reddit.com", title: "r/nvidia" },
      { host: "finance.yahoo.com", title: "NVIDIA Corporation (NVDA)" },
    ];
    const list = [
      dest("nvidia", 0, { title: "NVIDIA", host: "www.nvidia.com", official: true }),
      ...Array.from({ length: 19 }, (_, n) =>
        dest(`r${n}`, n + 1, {
          ...kinds[n % kinds.length]!,
          host: `${n}.${kinds[n % kinds.length]!.host}`,
        }),
      ),
    ];
    const search = { ...map(list), lead: "nvidia" };
    const at = (width: number, height: number) =>
      mapLayout(search, BORN, NONE, {
        wide: width >= WIDE,
        tall: Math.round((height - 144) / EXTENDS_TO / 40) * 40,
      });
    const laptop = at(1280, 803);
    expect(destinationsOf(laptop).length).toBeGreaterThanOrEqual(12);
    expect(laptop.rest?.count).toBe(list.length - destinationsOf(laptop).length);
    const wide = at(1728, 1117);
    expect(destinationsOf(wide).length).toBeGreaterThan(destinationsOf(laptop).length);
    // The site the query named stands in the middle, straight across from the search.
    const lead = laptop.pieces.find((piece) => piece.stop.endsWith("/nvidia"))!;
    const middle = laptop.branches.findIndex((one) => one.stops.includes(lead.stop));
    expect(middle).toBe(Math.floor((laptop.branches.length - 1) / 2));
    expect(laptop.trunk).toBeGreaterThan(lead.box.y);
    expect(laptop.trunk).toBeLessThan(lead.box.y + lead.box.height);
    expect(laptop.root.y + laptop.root.height / 2).toBe(laptop.trunk);
    expect(Math.min(...laptop.branches.map((one) => one.label.y))).toBe(0);
  });

  it("draws a small search as one short list on the trunk, without a fork", () => {
    const laid = mapLayout(map(many(2)), BORN, NONE);
    expect(laid.branches).toHaveLength(1);
    expect(laid.rest).toBeNull();
    expect(laid.branches[0]!.level).toBe(laid.trunk);
    // The trunk runs on along the list's one row: no fork, no curve.
    expect(laid.paths[0]!.d).toMatch(
      new RegExp(`^M ${MAP.root.width},${laid.trunk} L \\d+,${laid.trunk}$`, "u"),
    );
    expect(laid.paths.map((one) => one.d).join(" ")).not.toMatch(/[CSQT]/u);
  });

  it("keeps every slot when more destinations join the end", () => {
    const before = boxes(mapLayout(map(many(5), { live: true, more: true }), BORN, NONE));
    const after = boxes(mapLayout(map(many(9)), BORN, NONE));
    expect(before.size).toBeGreaterThan(1);
    for (const [stop, at] of before) expect(after.get(stop)).toEqual(at);
  });

  it("opens subpages beside their column and pushes only that branch right", () => {
    const list = SHOPPING.map((one) =>
      one.id === "serious"
        ? {
            ...one,
            subpages: [
              { id: "x", label: "Pricing" },
              { id: "y", label: "Docs" },
            ],
          }
        : one,
    );
    const search = map(list);
    const closed = mapLayout(search, BORN, NONE);
    const open = mapLayout(search, BORN, new Set([`${search.id}/serious`]));
    const x = (laid: MapLaid, id: string) =>
      laid.pieces.find((piece) => piece.stop.endsWith(`/${id}`))!.box.x;
    expect(x(open, "verge") - x(closed, "verge")).toBe(PITCH.sub);
    expect(open.pieces.filter((piece) => piece.kind === "sub")).toHaveLength(2);
    expect(x(open, "amazon")).toBe(x(closed, "amazon"));
    const subs = open.columns.find((one) => one.kind === "subs")!;
    expect(subs.parent).toBe(`d:${search.id}/serious`);
  });

  it("draws the reading stub before anything is named", () => {
    const laid = mapLayout(map([], { reading: true, live: true }), BORN, NONE);
    expect(laid.stub).not.toBeNull();
    expect(laid.width).toBe(MAP.root.width + MAP.stub);
  });

  it("keeps the root where it stood while reading as the branches arrive", () => {
    const births = new Births();
    const reading = map([], { reading: true, live: true });
    const first = mapLayout(reading, births.of(reading), NONE);
    const arrived = { ...map(SHOPPING.slice(0, 6)), id: reading.id };
    const born = mapLayout(arrived, births.of(arrived), NONE);
    expect(born.root.y).toBe(first.root.y);
    expect(born.trunk).toBe(first.trunk);
    expect(new Births().of(map(SHOPPING)).trunk).toBe(0);
  });

  it("stands as its first results where it has no picture, and as a plate once it found nothing", () => {
    const words = MAP.root.picture + MAP.root.words;
    const height = (search: MapSearch) => {
      const laid = mapLayout(search, BORN, NONE);
      return [rootFace(search), laid.root.height];
    };
    const found = map(SHOPPING);
    expect(height(found)).toEqual(["results", words]);
    expect(height({ ...found, results: { ...found.results, picture: PICTURE } })).toEqual([
      "picture",
      words,
    ]);
    // While its results are on their way it keeps their place, so nothing moves as they arrive.
    expect(height(map([], { reading: true, live: true }))).toEqual(["results", words]);
    expect(height(map([]))).toEqual(["plate", MAP.root.failed]);
    expect(height(map([], { failure: "no_results" }))).toEqual(["plate", MAP.root.failed]);
    expect(height({ ...found, spread: true })).toEqual(["plate", MAP.root.minHeight]);
  });

  it("opens a well for the engine's own page where the engine asks the person first", () => {
    for (const failure of ["consent", "challenge"] as const) {
      const laid = mapLayout(map([], { failure }), BORN, NONE);
      expect(laid.pieces).toEqual([]);
      expect(laid.well).toMatchObject({ width: MAP.well.width, height: MAP.well.height });
      expect(laid.well!.x).toBeGreaterThan(laid.root.x + laid.root.width);
      expect(laid.root.y + laid.root.height / 2).toBe(laid.trunk);
      expect(laid.well!.y + laid.well!.height / 2).toBe(laid.trunk);
      expect(laid.content).toEqual({
        x: 0,
        y: laid.well!.y,
        width: laid.well!.x + laid.well!.width,
        height: laid.well!.height,
      });
    }
    expect(mapLayout(map([], { failure: "blocked" }), BORN, NONE).well).toBeUndefined();
    expect(mapLayout(map(SHOPPING, { failure: "consent" }), BORN, NONE).well).toBeUndefined();
  });

  it("lays out twenty destinations in well under a millisecond", () => {
    const search = map(many(20));
    const runs = 200;
    const start = performance.now();
    for (let n = 0; n < runs; n++) mapLayout(search, BORN, NONE);
    const each = (performance.now() - start) / runs;
    expect(each).toBeLessThan(1);
  });
});

describe("map keys", () => {
  const search = map(TIDES);
  const laid = mapLayout(search, BORN, NONE);
  const keys = mapKeys(laid);
  const d = (id: string) => `d:${search.id}/${id}`;

  it("goes from the root straight across into the lead and back", () => {
    expect(keys.get(`s:${search.id}`)).toEqual({ right: d("noaa") });
    expect(keys.get(d("noaa"))?.left).toBe(`s:${search.id}`);
  });

  it("hangs the lead's sections beside it as small nodes, never chips", () => {
    const subs = laid.pieces.filter((piece) => piece.kind === "sub");
    expect(subs.length).toBeGreaterThan(0);
    expect(subs.length).toBeLessThanOrEqual(LEAD_SUBS);
    expect(subs.every((piece) => piece.kind === "sub" && piece.parent === d("noaa"))).toBe(true);
    expect(keys.get(d("noaa"))!.right).toBe(subs[0]!.stop);
    expect(keys.get(subs[0]!.stop)!.left).toBe(d("noaa"));
  });

  it("moves down a column, then on into the branch below", () => {
    expect(keys.get(d("britannica"))).toMatchObject({ down: d("khan") });
    expect(keys.get(d("khan"))).toMatchObject({ up: d("britannica") });
    const lead = laid.branches.findIndex((one) => one.stops.includes(d("noaa")));
    expect(lead).toBe(Math.floor((laid.branches.length - 1) / 2));
    const firstColumn = (branch: number) =>
      laid.columns.find((one) => one.kind === "items" && one.branch === branch)!;
    expect(keys.get(d("noaa"))!.down).toBe(firstColumn(lead + 1).stops[0]);
    expect(keys.get(firstColumn(0).stops.at(-1)!)!.down).toBe(laid.branches[1]!.stops[0]);
  });

  it("crosses a branch's columns by the nearest row", () => {
    const across = keys.get(d("britannica"))!.right!;
    expect(laid.pieces.find((piece) => piece.stop === across)!.box.y).toBe(
      laid.pieces.find((piece) => piece.stop === d("britannica"))!.box.y,
    );
  });

  it("goes home to the first destination and end to the last, in branch order", () => {
    const order = laid.branches.flatMap((one) => one.stops);
    expect(keys.get(d("reddit"))).toMatchObject({ home: order[0], end: order.at(-1) });
  });

  it("names every stop it moves to", () => {
    const stops = new Set([
      laid.head,
      ...laid.pieces.map((piece) => piece.stop),
      ...(laid.rest ? [laid.rest.stop] : []),
    ]);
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

describe("a map on the desk", () => {
  it("takes no room until its host can lay it out, then draws as one node", () => {
    const search = map(SHOPPING);
    const day = { key: "2026-11-30", entries: [search] };
    const view = { expanded: NONE, open: [search.id], lead: null, shown: NONE, marked: null };
    expect(layout([day], day.key, view).nodes).toEqual([]);
    const lay = (one: MapSearch) => {
      const laid = mapLayout(one, BORN, NONE);
      return { laid, keys: mapKeys(laid) };
    };
    const drawn = layout([day], day.key, { ...view, map: { lay } });
    expect(drawn.nodes.map((node) => node.kind)).toEqual(["map"]);
  });
});

it("lets Quick look read a destination at once", () => {
  vi.useFakeTimers();
  const search = map(TIDES);
  const glance = vi.fn();
  const read = vi.fn();
  const host = new MapHost({
    entries: () => [search],
    canAsk: () => false,
    intent: vi.fn(),
    domain: { ...domain, glance, read },
  });
  try {
    host.enter(search.id, "reddit");
    vi.advanceTimersByTime(500);
    host.enter(search.id, "nasa");
    host.toggleLook(search.id, "nasa");
    vi.advanceTimersByTime(500);
    expect(glance).not.toHaveBeenCalled();
    expect(read.mock.calls).toEqual([[search.id, "nasa"]]);
  } finally {
    host.dispose();
    vi.useRealTimers();
  }
});

it("remembers the last 256 touched maps, including a map touched again", () => {
  for (let i = 0; i < 256; i++) touch(`bounded-${i}`, i);
  touch("bounded-0", 300);
  touch("bounded-256", 301);
  expect(touchedAt("bounded-0")).toBe(300);
  expect(touchedAt("bounded-1")).toBeUndefined();
  expect(touchedAt("bounded-2")).toBe(2);
  expect(touchedAt("bounded-256")).toBe(301);
});

it("removing a map drops its fold, expansion and layout state without changing its neighbours", async () => {
  const host = new MapHost({
    entries: () => [],
    intent: () => {},
    canAsk: () => false,
    domain: await loadMaps(),
  });
  host.fold("a");
  host.fold("b");
  host.settleFold("b");
  host.expand("a", "child");
  host.expand("b", "child");
  host.select("d:a/child", "a");
  host.forget("a");
  host.settleFold("a");
  expect(host.isOpen("a")).toBe(true);
  expect(host.isOpen("b")).toBe(false);
  expect([...host.expanded]).toEqual(["b/child"]);
  expect(host.selected.size).toBe(0);
  host.dispose();

  const births = new Births();
  const reading = map([], { reading: true, live: true });
  const held = births.of(reading);
  const loaded = map(TIDES);
  expect(births.of(loaded)).toEqual(held);
  births.forget(loaded.id);
  expect(births.of(loaded).trunk).toBe(0);
});

it("folds a reopened desk's old maps, but never one kept open with the thread in front", () => {
  vi.useFakeTimers({ toFake: ["Date"], now: new Date(2026, 5, 15, 12) });
  onTestFinished(() => {
    vi.useRealTimers();
  });
  const long = Date.now() - FOLD_AFTER_MS * 4;
  const older = map(TIDES, { id: "q-kept-older", at: long });
  const newer = map(SHOPPING, { id: "q-kept-newer", at: long + 1000 });
  const host = new MapHost({
    entries: () => [newer, older],
    intent: () => {},
    canAsk: () => false,
    domain,
  });
  const started = (entry: { id: string }) => (entry.id === older.id ? long : long + 1000);
  host.sweep(started, null, (search) => search === older.id);
  expect(host.folding.has(older.id)).toBe(false);
  expect(host.folding.has(newer.id)).toBe(true);
  host.sweep(started, null);
  expect(host.folding.has(older.id)).toBe(true);
  host.dispose();
});

it("W on a destination watches it; with a modifier or off a destination it does nothing", () => {
  const watch = vi.fn();
  const where = {
    host: { watch } as unknown as MapHost,
    search: "s",
    stop: "d:s/a",
    moves: {},
    destination: "a",
  };
  const key = (over: Partial<KeyboardEvent>) =>
    ({
      key: "w",
      defaultPrevented: false,
      isComposing: false,
      altKey: false,
      metaKey: false,
      ctrlKey: false,
      shiftKey: false,
      preventDefault() {},
      stopPropagation() {},
      ...over,
    }) as KeyboardEvent;
  mapKey(key({}), where);
  expect(watch).toHaveBeenCalledExactlyOnceWith("s", "a");
  mapKey(key({ metaKey: true, ctrlKey: true }), where);
  mapKey(key({}), { ...where, destination: null });
  expect(watch).toHaveBeenCalledOnce();
});
