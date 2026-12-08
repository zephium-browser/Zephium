import { describe, expect, it } from "vitest";
import { opened, snapshot, tab, wireSearch } from "$shared/testing/home-wire";
import {
  dest,
  destinations,
  glanced,
  glanceFailed,
  mapSearchWire,
  reading,
  run,
  TIDES,
} from "$shared/testing/map-wire";
import { admitMapsWith, fromSnapshot } from "../admit";
import { mapSearch } from "../admit-map";
import { EMPTY_MAP, fold, replay } from "../fold";
import { MAX_DESTINATIONS, MAX_FACTS, MAX_SUBPAGES, type MapSearch } from "../model";
import { admitReading, admitReadingImage, READING } from "../reading";
import type { HomeSearchV1_Serialize, MapBlock } from "$shared/ipc/bindings";

admitMapsWith(mapSearch);
const NOW = Date.now();
const TABS = new Map(["t1", "t2"].map((id) => [id, tab(id, id)]));
const drawn = (wire: HomeSearchV1_Serialize) =>
  fromSnapshot(snapshot([wire]), { tabs: TABS }, NOW).today.entries[0] as MapSearch;

describe("map search admission", () => {
  it("draws destinations in the order they were named, the official one leading", () => {
    const search = drawn(mapSearchWire({ list: TIDES }));
    expect(search.kind).toBe("map");
    expect(search.state).toBe("settled");
    expect(search.destinations.map((one) => one.id)).toEqual(TIDES.map((one) => one.id));
    expect(search.lead).toBe("noaa");
  });

  it("leads only with an official first destination when nothing was named", () => {
    const list = [dest("a", 0), dest("b", 1, { official: true })];
    expect(drawn(mapSearchWire({ list })).lead).toBeNull();
  });

  it("is reading until destinations are named, then arriving while live", () => {
    expect(drawn(mapSearchWire({ reading: true, live: true })).state).toBe("reading");
    expect(drawn(mapSearchWire({ list: TIDES.slice(0, 2), live: true, more: true }))).toMatchObject(
      {
        state: "arriving",
        more: true,
      },
    );
  });

  it("keeps older native's place tree and draws native naming destinations as a map from the start", () => {
    const older = wireSearch({ id: "q-old", text: "vercel", at: NOW, live: true });
    expect(fromSnapshot(snapshot([older]), {}, NOW).today.entries[0]!.kind).toBe("place");
    const named = drawn(mapSearchWire({ kind: "place", reading: true, live: true }));
    expect(named).toMatchObject({ kind: "map", state: "reading" });
  });

  it("fails with native's reason, or as no results once nothing is named", () => {
    expect(drawn(mapSearchWire({ reading: true, failure: "challenge" }))).toMatchObject({
      state: "failed",
      failure: "challenge",
    });
    expect(drawn(mapSearchWire({ reading: true }))).toMatchObject({ failure: "no_results" });
  });

  it("drops hostile names and hosts and keeps every bound", () => {
    const list = [
      dest("x1", 0, { host: "javascript:alert(1)" }),
      dest("x2", 1, { title: "https://evil.example/phish", snippet: "www.evil.example" }),
      dest("x3", 2, {
        title: "Fine‮enil",
        subpages: Array.from({ length: 20 }, (_, n) => ({ id: `s${n}`, label: `Sub ${n}` })),
      }),
      dest("x2", 3),
      ...Array.from({ length: 30 }, (_, n) => dest(`many${n}`, n + 4)),
    ];
    const search = drawn(mapSearchWire({ list }));
    expect(search.destinations.some((one) => one.id === "x1")).toBe(false);
    const named = search.destinations.find((one) => one.id === "x2")!;
    expect(named.title).toBe(named.host);
    expect(named.snippet).toBeNull();
    const fine = search.destinations.find((one) => one.id === "x3")!;
    expect(fine.title).not.toContain("‮");
    expect(fine.subpages).toHaveLength(MAX_SUBPAGES);
    expect(search.destinations.length).toBeLessThanOrEqual(MAX_DESTINATIONS);
    expect(new Set(search.destinations.map((one) => one.id)).size).toBe(search.destinations.length);
    expect(search.destinations.map((one) => one.rank)).toEqual(
      search.destinations.map((_, n) => n),
    );
  });

  it("admits glance facts only in their shapes", () => {
    const facts = [
      { kind: "price", amount: "12.50", currency: "EUR" },
      { kind: "price", amount: "-1", currency: "EUR" },
      { kind: "price", amount: "12", currency: "euro" },
      { kind: "rating", tenths: 46, count: 1200 },
      { kind: "rating", tenths: 90, count: 1 },
      { kind: "duration", seconds: 754 },
      { kind: "date", which: "published", date: "2026-02-30" },
      { kind: "date", which: "starts", date: "2026-12-01" },
      { kind: "author", value: "https://a.example" },
      { kind: "location", value: "Lisbon" },
      { kind: "version", value: "2.1" },
      { kind: "in_stock", value: true },
    ] as never;
    const search = drawn(
      mapSearchWire({
        list: TIDES.slice(0, 1),
        glances: [glanced(3, "noaa", { facts, published: "1970-01-01" })],
      }),
    );
    const glance = search.destinations[0]!.glance;
    if (typeof glance !== "object" || "failed" in glance) throw new Error("glance not admitted");
    expect(glance.published).toBeNull();
    expect(glance.facts).toHaveLength(MAX_FACTS);
    expect(glance.facts.map((one) => one.kind)).toEqual([
      "price",
      "rating",
      "duration",
      "date",
      "location",
      "version",
    ]);
  });

  it("settles a destination with no glance as unreadable once the map ends", () => {
    const live = drawn(mapSearchWire({ list: TIDES.slice(0, 1), live: true }));
    expect(live.destinations[0]!.glance).toBe("reading");
    const done = drawn(mapSearchWire({ list: TIDES.slice(0, 1) }));
    expect(done.destinations[0]!.glance).toEqual({ failed: "unreadable" });
  });

  it("joins opened pages to their destination and its subpages", () => {
    const pages = [
      opened("noaa", "NOAA", "noaa.gov", "t1"),
      opened("noaa-s2", "Causes", "noaa.gov", "t2"),
    ];
    const one = drawn(mapSearchWire({ list: TIDES, pages })).destinations[0]!;
    expect(one.opened).toEqual({ tab: "t1" });
    expect(one.subs.get("s2")).toBe("t2");
  });

  it("leaves pages whose rows name no destination of the map unjoined", () => {
    const pages = [
      opened("ghost", "Ghost", "ghost.example", "t1"),
      opened("ghost-s2", "Ghost", "ghost.example", "t2"),
      opened("noaa", "NOAA", "noaa.gov", "t1", 1),
    ];
    const search = drawn(mapSearchWire({ list: TIDES, pages }));
    expect(search.destinations.every((one) => !one.opened && !one.subs.size)).toBe(true);
    expect(search.pages.some((one) => one.from?.kind === "destination")).toBe(false);
  });

  it("gives a closed page the icon native holds for the result it was opened from", () => {
    const icon = { origin: "https://noaa.gov", revision: "r1" };
    const marks = { noaa: { icon }, ["__proto__"]: { icon: { origin: "x", revision: "y" } } };
    const pages = [
      opened("noaa", "NOAA", "noaa.gov", null),
      opened("britannica", "Tide", "britannica.com", null),
    ];
    const search = drawn(mapSearchWire({ list: TIDES, pages, marks }));
    expect(search.pages.map((one) => one.icon)).toEqual([icon, null]);
  });

  it("takes marks by destination id and only well-formed colours", () => {
    const marks = {
      britannica: { colour: "red" },
      noaa: { colour: "#1A2B3C", card_picture: "zephium-image://card/1" },
    };
    const [first, second] = drawn(mapSearchWire({ list: TIDES.slice(0, 2), marks })).destinations;
    expect(first!.colour).toBe("#1a2b3c");
    expect(second!.colour).toBeNull();
  });
});

describe("map fold", () => {
  it("keeps the first order and appends what a later list adds", () => {
    const map = replay(
      [
        destinations(1, [dest("a", 0), dest("b", 1)]),
        destinations(2, [dest("c", 0), dest("a", 1), dest("b", 2)], true),
      ],
      true,
    );
    expect(map.destinations!.map((one) => one.id)).toEqual(["a", "b", "c"]);
    expect(map.more).toBe(true);
  });

  it("ignores stale changes and glances for destinations it never named", () => {
    let map = fold(EMPTY_MAP, destinations(2, [dest("a", 0)]));
    expect(fold(map, glanced(1, "a"))).toBe(map);
    map = fold(map, glanced(3, "ghost"));
    expect(map.glances.size).toBe(0);
    map = fold(map, glanced(4, "a", { text: "Read" }));
    expect(fold(map, glanceFailed(5, "a", "timeout")).glanceFailed.size).toBe(0);
  });

  it("caps destinations however many lists arrive", () => {
    let map = EMPTY_MAP;
    for (let n = 0; n < 40; n++) map = fold(map, destinations(n + 1, [dest(`d${n}`, 0)]));
    expect(map.destinations).toHaveLength(MAX_DESTINATIONS);
  });
});

describe("quick look reading", () => {
  it("admits a reading's blocks", () => {
    const read = admitReading(reading())!;
    expect(read.blocks.map((one) => one.kind)).toEqual(["heading", "paragraph", "list", "rule"]);
    expect(read.truncated).toBe(false);
  });

  it("refuses a reading with no title or nothing to show", () => {
    expect(admitReading(reading({ title: "" }))).toBeNull();
    expect(admitReading(reading({ blocks: [] }))).toBeNull();
    expect(admitReading(null)).toBeNull();
  });

  it("keeps links and images as bounded indexes and drops addresses", () => {
    const blocks: MapBlock[] = [
      {
        kind: "paragraph",
        runs: [run("see", { link: 3 }), run("bad", { link: 9999 }), run("https://x.example")],
      },
      { kind: "image", index: 99, alt: null, caption: null, ratio_milli: 1500 },
      { kind: "image", index: 2, alt: "Tide chart", caption: null, ratio_milli: 1500 },
      { kind: "heading", level: 7, text: "Odd" },
    ];
    const read = admitReading(reading({ blocks }))!;
    const [paragraph, image, heading] = read.blocks;
    expect(paragraph).toMatchObject({ runs: [{ link: 3 }, { link: null }] });
    expect(image).toMatchObject({ kind: "image", index: 2, ratio: 1.5 });
    expect(heading).toMatchObject({ level: 4 });
    expect(read.truncated).toBe(true);
  });

  it("cuts a long reading and says so", () => {
    const blocks: MapBlock[] = Array.from({ length: READING.blocks + 40 }, (_, n) => ({
      kind: "paragraph",
      runs: [run(`Paragraph ${n} `.repeat(60))],
    }));
    const read = admitReading(reading({ blocks }))!;
    expect(read.truncated).toBe(true);
    expect(read.blocks.length).toBeLessThanOrEqual(READING.blocks);
    const text = read.blocks.flatMap((one) =>
      one.kind === "paragraph" ? one.runs.map((r) => r.text) : [],
    );
    expect(text.join("").length).toBeLessThanOrEqual(READING.text);
  });

  it("bounds tables and code", () => {
    const read = admitReading(
      reading({
        blocks: [
          {
            kind: "table",
            header: ["a"],
            rows: Array.from({ length: 50 }, () => Array(20).fill("x".repeat(300))),
          },
          { kind: "code", text: "let a = 1;\r\n".repeat(2000), language: "js" },
        ],
      }),
    )!;
    const [table, code] = read.blocks;
    if (table?.kind !== "table" || code?.kind !== "code") throw new Error("blocks not admitted");
    expect(table.rows).toHaveLength(READING.rows);
    expect(table.rows[0]).toHaveLength(READING.cols);
    expect(table.rows[0]![0]!.length).toBeLessThanOrEqual(READING.cell);
    expect(code.text.length).toBeLessThanOrEqual(READING.code);
    expect(code.text).not.toContain("\r");
  });
});

describe("quick look pictures", () => {
  const search = "0123456789abcdef";
  const id = "fedcba9876543210";
  const at = (origin: string, tail = "") => `${origin}/reading/${search}/${id}/3${tail}`;

  it("admits the reading address native serves, on either origin", () => {
    for (const origin of ["zephium-preview://localhost", "http://zephium-preview.localhost"])
      expect(admitReadingImage(at(origin), search, id, 3)).toBe(at(origin));
  });

  it("refuses a reading address that is not exactly this picture", () => {
    const origin = "zephium-preview://localhost";
    expect(admitReadingImage(at(origin, "?v=1"), search, id, 3)).toBeNull();
    expect(admitReadingImage(at(origin, "/x"), search, id, 3)).toBeNull();
    expect(admitReadingImage(at(origin), search, id, 4)).toBeNull();
    expect(admitReadingImage(at(origin), "1111111111111111", id, 3)).toBeNull();
    expect(admitReadingImage(at(origin), search, "1111111111111111", 3)).toBeNull();
    const last = `${origin}/reading/${search}/${id}/${READING.images}`;
    expect(admitReadingImage(last, search, id, READING.images)).toBeNull();
    expect(admitReadingImage(`${origin}/reading/${search}/${id}/03`, search, id, 3)).toBeNull();
    expect(
      admitReadingImage(`https://example.com/reading/${search}/${id}/3`, search, id, 3),
    ).toBeNull();
    expect(admitReadingImage(42, search, id, 3)).toBeNull();
  });
});
