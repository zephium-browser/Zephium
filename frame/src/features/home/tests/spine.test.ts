import { describe, expect, it } from "vitest";
import type { MomentView, ThreadView } from "$shared/ipc/bindings";
import { overlaps } from "$shared/canvas";
import { loadMaps, threads, type HomeModel, type MapSearch } from "$domain/home";
import { wireSearch } from "$shared/testing/home-wire";
import { mapSearchWire, TIDES } from "$shared/testing/map-wire";
import { FOLLOW, spine, trailStop, type SpineView } from "../lib/spine";
import type { HomeNode } from "../lib/layout";
import { mapKeys } from "../lib/map/keys";
import { mapLayout } from "../lib/map/layout";
import * as fixture from "./fixtures";

const maps = await loadMaps();
maps.start();

/** One native thread holding these moments, each following the one before from its node. */
function joined(ids: readonly string[]) {
  const moments = ids.map((id, index): MomentView => ({
    id,
    kind: "search",
    query: id,
    engine: null,
    agent: null,
    at: index + 1,
    map_ref: null,
    result_ref: null,
    source_moment: index ? ids[index - 1]! : null,
    pages: [],
    contacted_hosts: 0,
  }));
  const thread: ThreadView = {
    id: "t-joined" as ThreadView["id"],
    title: ids[0]!,
    created: 1,
    updated: ids.length,
    moments: moments.toReversed(),
  };
  const nodes = new Map(ids.slice(1).map((id, index) => [id, `s:${ids[index]}`]));
  return { native: [thread], nodes };
}

function desk(
  model: HomeModel,
  view: Partial<SpineView> = {},
  held: ReturnType<typeof joined> | null = null,
) {
  const { threads: all } = threads.deskThreads(model, held?.native ?? null, held?.nodes);
  const laid = spine([model.today, ...model.earlier], {
    expanded: new Set(),
    shown: new Set(),
    open: [],
    lead: null,
    marked: null,
    threads: all,
    current: null,
    overview: false,
    ...view,
  });
  return { threads: all, laid };
}
const trails = (nodes: readonly HomeNode[]) =>
  nodes.filter((node): node is Extract<HomeNode, { kind: "trail" }> => node.kind === "trail");
/** Where the column of stacks ends on the right: its widest thread or kept page. */
const columnEnd = (nodes: readonly HomeNode[]) =>
  Math.max(
    ...nodes
      .filter((node) => node.kind === "trail" || node.kind === "address")
      .map((node) => node.box.x + node.box.width),
  );

describe("the desk's time spine", () => {
  it("folds every earlier thread into a stack, one column left of the open thread, newest at the top", () => {
    const { threads: all, laid } = desk(fixture.today());
    const cards = trails(laid.nodes);
    const newest = all.at(-1)!;
    expect(cards.map((card) => card.thread.id)).toEqual(
      all
        .slice(0, -1)
        .map((thread) => thread.id)
        .toReversed(),
    );
    expect(cards.some((card) => card.current)).toBe(false);
    expect(new Set(cards.map((card) => card.box.x)).size).toBe(1);
    for (let index = 1; index < cards.length; index++)
      expect(cards[index]!.box.y).toBeGreaterThan(
        cards[index - 1]!.box.y + cards[index - 1]!.box.height,
      );
    const root = laid.lanes[newest.moments[0]!.id]!.head;
    expect(columnEnd(laid.nodes)).toBeLessThan(root.x);
    expect(cards[0]!.box.y).toBe(root.y);
    expect(laid.nodes.some((node) => node.kind === "chip" || node.kind === "folded")).toBe(false);
  });

  it("stacks the other threads beside the thread opened instead", () => {
    const model = fixture.today();
    const before = desk(model);
    const opened = before.threads[0]!;
    const after = desk(model, { current: opened.id });
    const cards = trails(after.laid.nodes);
    expect(cards.map((card) => card.thread.id)).toEqual(
      before.threads
        .slice(1)
        .map((thread) => thread.id)
        .toReversed(),
    );
    const root = after.laid.lanes[opened.moments[0]!.id]!.head;
    expect(columnEnd(after.laid.nodes)).toBeLessThan(root.x);
    expect(after.laid.lanes[opened.moments[0]!.id]).toBeDefined();
    expect(after.laid.lanes[before.threads.at(-1)!.moments[0]!.id]).toBeUndefined();
  });

  it("never lays two things over each other, whichever thread is open", () => {
    const model = fixture.today();
    for (const thread of desk(model).threads) {
      const { laid } = desk(model, { current: thread.id });
      const cards = trails(laid.nodes).map((card) => card.box);
      const placed = laid.stops
        .filter((stop) => !stop.id.startsWith("tr:"))
        .map((stop) => stop.rect);
      for (const card of cards)
        for (const rect of placed)
          expect(overlaps(card, rect), `${thread.id} card over a place`).toBe(false);
    }
  });

  it("keeps a moment the person moved by hand exactly where they put it, the stacks beside it", () => {
    const model = fixture.today();
    const { threads: all } = desk(model);
    const moment = all.at(-1)!.moments[0]!.id;
    const free = desk(model).laid;
    const put = { x: 4000, y: 900 };
    const { laid } = desk(model, {
      pinned: (thing) => (thing.search === moment ? put : undefined),
    });
    expect(laid.nodes.find((node) => node.id === `s:${moment}`)?.box).toMatchObject(put);
    const head = laid.lanes[moment]!.head;
    const first = trails(laid.nodes)[0]!;
    expect(columnEnd(laid.nodes)).toBeLessThan(head.x);
    expect(trails(laid.nodes).map((one) => one.box.y - first.box.y)).toEqual(
      trails(free.nodes).map((one) => one.box.y - trails(free.nodes)[0]!.box.y),
    );
  });

  it("grows a follow-up right of everything before it, level with the node it was asked from", () => {
    const model = fixture.home([fixture.raycast(), fixture.stripe()]);
    const [older, newer] = threads
      .deskThreads(model, null)
      .threads.map((thread) => thread.moments[0]!.id);
    const { threads: all, laid } = desk(model, {}, joined([older!, newer!]));
    expect(all).toHaveLength(1);
    expect(all[0]!.moments.map((one) => one.from?.moment ?? null)).toEqual([null, older]);
    expect(trails(laid.nodes)).toEqual([]);
    const first = laid.lanes[older!]!;
    const source = laid.stops.find((stop) => stop.id === `s:${older}`)!.rect;
    const head = laid.nodes.find((node) => node.id === `s:${newer}`)!.box;
    expect(head.x).toBeGreaterThan(first.box.x + first.box.width);
    expect(Math.abs(head.y + head.height / 2 - (source.y + source.height / 2))).toBeLessThanOrEqual(
      8,
    );
    expect(laid.nodes.some((node) => node.id === `f:${newer}` && node.kind === "lines")).toBe(true);
  });

  it("stands every thread as its card in the overview, the current one marked", () => {
    const { threads: all, laid } = desk(fixture.today(), { overview: true });
    const cards = trails(laid.nodes);
    expect(cards).toHaveLength(all.length);
    expect(laid.nodes.some((node) => node.kind === "request")).toBe(false);
    const marked = desk(fixture.today(), { overview: true, current: all[1]!.id }).laid;
    expect(
      trails(marked.nodes)
        .filter((card) => card.current)
        .map((card) => card.thread.id),
    ).toEqual([all[1]!.id]);
    expect(laid.first).toBe(trailStop(all.at(-1)!.id));
  });

  it("wraps a long overview into rows that read oldest first, with arrows across them", () => {
    const { threads: all, laid } = desk(fixture.busy(), { overview: true });
    const cards = trails(laid.nodes);
    expect(cards.length).toBeGreaterThan(12);
    const rows = [...new Set(cards.map((card) => card.box.y))].sort((a, b) => a - b);
    expect(rows.length).toBeGreaterThan(1);
    const xs = laid.nodes.map((node) => node.box.x + node.box.width);
    const ys = laid.nodes.map((node) => node.box.y + node.box.height);
    const span = Math.max(...xs) - Math.min(...laid.nodes.map((node) => node.box.x));
    const tall = Math.max(...ys) - Math.min(...laid.nodes.map((node) => node.box.y));
    expect(span / tall).toBeLessThan(4);
    for (const [index, card] of cards.entries())
      for (const other of cards.slice(index + 1)) expect(overlaps(card.box, other.box)).toBe(false);
    expect(cards[0]!.thread.id).toBe(all[0]!.id);
    const first = laid.stops.find((stop) => stop.id === trailStop(all[0]!.id))!;
    expect(first.moves.down).toBeDefined();
    // Without the overview the stacks stay one column.
    const plain = trails(desk(fixture.busy()).laid.nodes);
    expect(new Set(plain.map((card) => card.box.x)).size).toBe(1);
  });

  it("draws one search alone with no spine at all", () => {
    const { laid } = desk(fixture.home([fixture.raycast()]));
    expect(trails(laid.nodes)).toEqual([]);
    expect(laid.lanes["q-raycast"]!.box.y).toBe(0);
  });

  it("walks the stacks with the arrows and steps right into the thread open beside them", () => {
    const { threads: all, laid } = desk(fixture.today());
    const stop = (id: string) => laid.stops.find((one) => one.id === id)!;
    const newest = trailStop(all.at(-2)!.id);
    const root = `s:${all.at(-1)!.moments[0]!.id}`;
    expect(laid.stops.some((one) => one.id === trailStop(all.at(-1)!.id))).toBe(false);
    expect(stop(newest).moves).toMatchObject({ right: root, down: trailStop(all.at(-3)!.id) });
    expect(stop(newest).moves.up).toBeUndefined();
    expect(stop(trailStop(all[0]!.id)).moves.down).toBeUndefined();
    expect(stop(trailStop(all[0]!.id)).moves.up).toBeDefined();
    expect(stop(root).moves.left).toBe(newest);
  });

  it("folds every thread to its card when an agent request is the newest work, even a lone search", () => {
    const { threads: all, laid } = desk(fixture.today(), { settled: true });
    expect(trails(laid.nodes).map((card) => card.thread.id)).toEqual(
      all.map((one) => one.id).toReversed(),
    );
    expect(trails(laid.nodes).some((card) => card.current)).toBe(false);
    expect(laid.nodes.some((node) => node.kind === "map" || node.kind === "request")).toBe(false);
    // The newer work stands from the origin rightwards; the stacks keep to its left.
    expect(columnEnd(laid.nodes)).toBeLessThanOrEqual(0);
    const lone = desk(fixture.home([fixture.raycast()]), { settled: true }).laid;
    expect(trails(lone.nodes)).toHaveLength(1);
  });

  it("lays the thread open below the agents' work, its stacks beside it", () => {
    const work = [
      { x: 0, y: 0, width: 1400, height: 620 },
      { x: 0, y: 700, width: 1100, height: 480 },
    ];
    const { threads: all, laid } = desk(fixture.today(), { around: work });
    const open = laid.lanes[all.at(-1)!.moments[0]!.id]!;
    const cards = trails(laid.nodes);
    for (const box of work) {
      expect(overlaps(open.box, box)).toBe(false);
      for (const card of cards) expect(overlaps(card.box, box)).toBe(false);
    }
    expect(open.box.y).toBeGreaterThanOrEqual(1180);
    expect(cards[0]!.box.y).toBe(open.head.y);
    expect(columnEnd(laid.nodes)).toBeLessThan(open.box.x);
  });

  it("starts its own thread for a search native has not threaded yet", () => {
    const model = fixture.home([fixture.raycast(), fixture.stripe()]);
    const held = joined(["q-gone", "q-payments"]);
    const all = threads.deskThreads(model, held.native, held.nodes).threads;
    expect(all.map((thread) => thread.moments.map((one) => [one.id, one.from]))).toEqual([
      [["q-raycast", null]],
      [["q-payments", null]],
    ]);
  });
});

describe("a desk reopened on a thread of a map and its follow-up", () => {
  const map = {
    lay: (search: MapSearch) => {
      const laid = mapLayout(search, { trunk: 0 }, new Set());
      return { laid, keys: mapKeys(laid) };
    },
  };
  const apple = mapSearchWire({
    id: "q-apple",
    text: "apple",
    list: TIDES,
    at: fixture.NOW - 2 * 3_600_000,
  });
  const followUps = {
    results: wireSearch({
      id: "q-zephium",
      text: "zephium",
      kind: "other",
      engine: "duckduckgo",
      at: fixture.NOW - 3_600_000,
    }),
    reading: mapSearchWire({
      id: "q-zephium",
      text: "zephium",
      reading: true,
      live: true,
      at: fixture.NOW - 3_600_000,
    }),
  };
  const reopened = (follow: keyof typeof followUps, view: Partial<SpineView>) =>
    desk(
      fixture.home([followUps[follow], apple]),
      { map, ...view },
      joined(["q-apple", "q-zephium"]),
    ).laid;
  const node = (laid: ReturnType<typeof reopened>, id: string) =>
    laid.nodes.find((one) => one.id === id);

  for (const follow of ["results", "reading"] as const)
    it(`grows the ${follow} follow-up FOLLOW right of what the map before it draws`, () => {
      const open = reopened(follow, {});
      const drawn = node(open, "m:q-apple");
      expect(drawn?.kind).toBe("map");
      if (drawn?.kind !== "map") return;
      const { content } = drawn.laid;
      const edge = drawn.box.x + content.x + content.width;
      expect(open.lanes["q-zephium"]!.head.x - edge).toBe(FOLLOW);
    });

  for (const follow of ["results", "reading"] as const)
    it(`stands a map its host folded as its chip, the ${follow} follow-up FOLLOW right of it`, () => {
      const laid = reopened(follow, { folded: (search) => search === "q-apple" });
      expect(node(laid, "m:q-apple")).toBeUndefined();
      const chip = node(laid, "c:q-apple");
      expect(chip?.kind).toBe("chip");
      const head = laid.lanes["q-zephium"]!.head;
      expect(head.x - (chip!.box.x + chip!.box.width)).toBe(FOLLOW);
      const line = node(laid, "f:q-zephium")!.box;
      expect(line.width).toBe(FOLLOW);
    });
});
