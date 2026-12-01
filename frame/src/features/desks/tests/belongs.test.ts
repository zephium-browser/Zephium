import { describe, expect, test } from "vitest";
import type { MomentView, ThreadView } from "$shared/ipc/bindings";
import type { DeskCard } from "$domain/desks";
import { belongsTo, followsTopic } from "../lib/belongs";
import { suggestion } from "../lib/suggest.svelte";

const card = (id: string, name: string | null, requests: string[] = [], archived = false) =>
  ({
    id,
    name,
    titled: name !== null,
    requests,
    used: 0,
    front: false,
    revision: "1",
    searches: requests.length,
    pages: 0,
    unreadable: 0,
    empty: requests.length === 0,
    ...(archived ? { archived: true } : {}),
  }) satisfies DeskCard;

const NOW = 1_800_000_000_000;
const moment = (id: string, query: string, at: number, map = true): MomentView => ({
  id,
  kind: "search",
  query,
  engine: null,
  agent: null,
  at,
  map_ref: map ? `map-${id}` : null,
  result_ref: null,
  source_moment: null,
  pages: [],
  contacted_hosts: 0,
});
const thread = (id: string, moments: MomentView[]): ThreadView => ({
  id,
  title: moments[0]!.query,
  created: moments[0]!.at,
  updated: moments.at(-1)!.at,
  moments,
});

describe("followsTopic", () => {
  test("matches the threads lane: half the distinct words, stop words aside", () => {
    expect(followsTopic("flights to lisbon in march", ["lisbon march flights"])).toBe(true);
    expect(followsTopic("the best hotels in lisbon", ["flights to lisbon march"])).toBe(false);
    expect(followsTopic("what is the", ["the what"])).toBe(false);
    expect(followsTopic("lisbon", [])).toBe(false);
  });

  test("refuses words that carry control characters or run too long", () => {
    expect(followsTopic("lisbon\u0007march", ["lisbon march"])).toBe(false);
    expect(followsTopic("lisbon ".repeat(4000), ["lisbon"])).toBe(false);
  });

  test("reads only the nine most recent", () => {
    const recent = [...Array.from({ length: 9 }, (_, at) => `noise ${at}`), "lisbon march"];
    expect(followsTopic("lisbon march", recent)).toBe(false);
  });
});

describe("belongsTo", () => {
  const desks = [
    card("front", "Kitchen", ["induction hob 60cm"]),
    card("trip", "Trip to Lisbon", ["flights lisbon march"]),
    card("old", "Lisbon hotels", ["lisbon hotels"], true),
  ];

  test("names the one other desk a search clearly follows", () => {
    expect(belongsTo("cheap flights lisbon march", desks, "front")?.id).toBe("trip");
  });

  test("never the desk in front, an archived desk, or two at once", () => {
    expect(belongsTo("induction hob 60cm", desks, "front")).toBeNull();
    expect(belongsTo("lisbon hotels", desks, "front")).toBeNull();
    const twins = [...desks, card("twin", null, ["flights lisbon march"])];
    expect(belongsTo("cheap flights lisbon march", twins, "front")).toBeNull();
  });
});

describe("suggestion", () => {
  const others = [card("trip", "Trip to Lisbon", ["flights lisbon march"])];
  const fresh = NOW - 60_000;

  test("offers the newest drawn search a better desk", () => {
    const list = [
      thread("t1", [moment("m1", "induction hob 60cm", fresh - 3_600_000)]),
      thread("t2", [moment("m2", "cheap flights lisbon march", fresh)]),
    ];
    const found = suggestion("front", list, others, NOW, new Set());
    expect(found?.desk.id).toBe("trip");
    expect(found?.moment.id).toBe("m2");
  });

  test("stays quiet for an old, undrawn, dismissed or on-topic search", () => {
    const at = (query: string, when: number, map = true) => [
      thread("t", [moment("m", query, when, map)]),
    ];
    const query = "cheap flights lisbon march";
    expect(suggestion("front", at(query, NOW - 20 * 60_000), others, NOW, new Set())).toBeNull();
    expect(suggestion("front", at(query, fresh, false), others, NOW, new Set())).toBeNull();
    expect(suggestion("front", at(query, fresh), others, NOW, new Set(["m"]))).toBeNull();
    const onTopic = [
      thread("t1", [moment("m1", "lisbon march flights", fresh - 1000)]),
      thread("t2", [moment("m2", query, fresh)]),
    ];
    expect(suggestion("front", onTopic, others, NOW, new Set())).toBeNull();
  });
});
