import { describe, expect, it } from "vitest";
import type { MomentView, ThreadView } from "$shared/ipc/bindings";
import { FLOW, foldedOrder, openRun, overlaps } from "$shared/canvas";
import {
  loadMaps,
  threads,
  type HomeModel,
  type MapSearch,
  type ThreadView as DeskThread,
} from "$domain/home";
import { wireSearch } from "$shared/testing/home-wire";
import { mapSearchWire, TIDES } from "$shared/testing/map-wire";
import { AGENT_RUN, spine, trailStop, type SpineView } from "../lib/spine";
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
    at: fixture.NOW - (ids.length - index) * 60_000,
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

/** The desk as the flow draws it: the run picked open, else the newest; every other folded. */
function desk(
  model: HomeModel,
  view: Partial<SpineView> & { picked?: string | null } = {},
  held: ReturnType<typeof joined> | null = null,
) {
  const { threads: all } = threads.deskThreads(model, held?.native ?? null, held?.nodes);
  const runs = all.flatMap((thread) =>
    thread.moments.map((moment) => ({ key: moment.id, at: moment.at })),
  );
  const run = view.overview ? null : openRun(runs, view.picked ?? null);
  const laid = spine([model.today, ...model.earlier], {
    expanded: new Set(),
    shown: new Set(),
    open: [],
    lead: null,
    marked: null,
    threads: all,
    run,
    folded: foldedOrder(runs, run),
    overview: false,
    ...view,
  });
  return { threads: all, runs, run, laid };
}
const trails = (nodes: readonly HomeNode[]) =>
  nodes.filter((node): node is Extract<HomeNode, { kind: "trail" }> => node.kind === "trail");
/** Where the column of stacks ends on the right. */
const columnEnd = (nodes: readonly HomeNode[]) =>
  Math.max(
    ...nodes
      .filter((node) => node.kind === "trail" || node.kind === "address")
      .map((node) => node.box.x + node.box.width),
  );

describe("the desk's one run open", () => {
  it("opens the newest run and folds every other into one column of stacks, newest at the top", () => {
    const { runs, run, laid } = desk(fixture.today());
    const cards = trails(laid.nodes);
    expect(run).toBe(runs.toSorted((a, b) => b.at - a.at)[0]!.key);
    expect(cards.map((card) => card.thread.moments[0]!.id)).toEqual(
      foldedOrder(runs, run).filter((key) => cards.some((card) => card.thread.id === key)),
    );
    expect(cards.length).toBeGreaterThan(1);
    expect(new Set(cards.map((card) => card.box.width))).toEqual(new Set([FLOW.stack.width]));
    expect(new Set(cards.map((card) => card.box.height))).toEqual(new Set([FLOW.stack.height]));
    expect(new Set(cards.map((card) => card.box.x)).size).toBe(1);
    for (let index = 1; index < cards.length; index++)
      expect(cards[index]!.box.y).toBeGreaterThan(
        cards[index - 1]!.box.y + cards[index - 1]!.box.height,
      );
    expect(columnEnd(laid.nodes)).toBe(laid.anchor.x - FLOW.aside);
    expect(laid.nodes.some((node) => node.id === `f:${run}` && node.kind === "lines")).toBe(true);
  });

  it("opens the run picked by hand instead, folding the newest with the rest", () => {
    const model = fixture.today();
    const before = desk(model);
    const picked = before.runs.find((one) => one.key !== before.run)!.key;
    const after = desk(model, { picked });
    expect(after.run).toBe(picked);
    expect(trails(after.laid.nodes).map((card) => card.thread.moments[0]!.id)).toContain(
      before.run,
    );
    expect(after.laid.lanes[picked]).toBeDefined();
    expect(after.laid.lanes[before.run!]).toBeUndefined();
  });

  it("never lays two things over each other, whichever run is open", () => {
    const model = fixture.today();
    for (const { key } of desk(model).runs) {
      const { laid } = desk(model, { picked: key });
      const cards = trails(laid.nodes).map((card) => card.box);
      const placed = laid.stops
        .filter((stop) => !stop.id.startsWith("tr:"))
        .map((stop) => stop.rect);
      for (const card of cards)
        for (const rect of placed)
          expect(overlaps(card, rect), `${key} stack over a place`).toBe(false);
    }
  });

  it("keeps a run the person moved by hand where they put it, the stacks beside it", () => {
    const model = fixture.today();
    const { run } = desk(model);
    const put = { x: 4000, y: 900 };
    const { laid } = desk(model, {
      pinned: (thing) => (thing.search === run ? put : undefined),
    });
    expect(laid.nodes.find((node) => node.id === `s:${run}`)?.box).toMatchObject(put);
    expect(columnEnd(laid.nodes)).toBeLessThan(laid.lanes[run!]!.head.x);
  });

  it("opens a follow-up where the run before it stood, that one the top stack", () => {
    const model = fixture.home([fixture.raycast(), fixture.stripe()]);
    const [older, newer] = threads
      .deskThreads(model, null)
      .threads.map((thread) => thread.moments[0]!.id);
    const { run, laid } = desk(model, {}, joined([older!, newer!]));
    expect(run).toBe(newer);
    expect(trails(laid.nodes).map((card) => card.thread.moments[0]!.id)).toEqual([older]);
    expect(laid.lanes[older!]).toBeUndefined();
    expect(laid.anchor).toEqual({ x: 0, y: 0 });
  });

  it("stands every run as its stack in the overview, as a page read along its rows", () => {
    const { laid } = desk(fixture.busy(), { overview: true });
    const cards = trails(laid.nodes);
    expect(cards.length).toBeGreaterThan(12);
    expect(laid.nodes.some((node) => node.kind === "request" || node.kind === "map")).toBe(false);
    expect(new Set(cards.map((card) => card.box.y)).size).toBeGreaterThan(1);
    for (const [index, card] of cards.entries())
      for (const other of cards.slice(index + 1)) expect(overlaps(card.box, other.box)).toBe(false);
    expect(laid.stops.find((stop) => stop.id === cards[0]!.id)!.moves.down).toBeDefined();
  });

  it("draws one search alone with no stacks at the origin", () => {
    const { laid } = desk(fixture.home([fixture.raycast()]));
    expect(trails(laid.nodes)).toEqual([]);
    expect(laid.anchor).toEqual({ x: 0, y: 0 });
    expect(laid.lanes["q-raycast"]).toBeDefined();
  });

  it("walks the stacks with the arrows and steps right into the open run", () => {
    const { run, laid } = desk(fixture.today());
    const cards = trails(laid.nodes).map((card) => card.id);
    const stop = (id: string) => laid.stops.find((one) => one.id === id)!;
    const root = `s:${run}`;
    expect(stop(cards[0]!).moves).toMatchObject({ right: root, down: cards[1] });
    expect(stop(cards[0]!).moves.up).toBeUndefined();
    expect(stop(cards.at(-1)!).moves.down).toBeUndefined();
    expect(stop(root).moves.left).toBe(cards[0]);
    expect(stop(cards[0]!).activate).toMatchObject({ kind: "run" });
  });

  it("folds every search when an agent request is open, keeping its room at the anchor", () => {
    const model = fixture.today();
    const key = `${AGENT_RUN}card`;
    const { runs } = desk(model);
    const agent: DeskThread = {
      id: key,
      title: "Compare quiet keyboards",
      created: fixture.NOW,
      updated: fixture.NOW,
      moments: [],
    };
    const all = [...runs, { key, at: fixture.NOW + 1 }];
    const { laid } = desk(model, {
      run: key,
      folded: foldedOrder(all, key),
      agents: new Map([[key, agent]]),
      agentSize: { width: 1200, height: 640 },
    });
    const searches = trails(laid.nodes);
    expect(searches.length).toBeGreaterThan(1);
    expect(laid.nodes.some((node) => node.kind === "map" || node.kind === "request")).toBe(false);
    expect(laid.anchor).toEqual({ x: 0, y: 0 });
    expect(columnEnd(laid.nodes)).toBe(-FLOW.aside);
    expect(laid.stops.some((stop) => stop.id === trailStop(key))).toBe(false);
  });

  it("stands the open run clear below the person's own things, its stacks beside it", () => {
    const things = [
      { x: 0, y: 0, width: 1400, height: 620 },
      { x: 0, y: 700, width: 1100, height: 480 },
    ];
    const { run, laid } = desk(fixture.today(), { around: things });
    const open = laid.lanes[run!]!;
    for (const box of things) expect(overlaps(open.box, box)).toBe(false);
    expect(laid.anchor.y).toBeGreaterThanOrEqual(700 + 480 + FLOW.below);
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

describe("a desk reopened on a map and its follow-up", () => {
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

  for (const follow of ["results", "reading"] as const)
    it(`opens the ${follow} follow-up with the map before it as its stack`, () => {
      const { run, laid } = desk(
        fixture.home([followUps[follow], apple]),
        { map },
        joined(["q-apple", "q-zephium"]),
      );
      expect(run).toBe("q-zephium");
      expect(laid.nodes.find((node) => node.id === "m:q-apple")).toBeUndefined();
      expect(trails(laid.nodes).map((card) => card.thread.moments[0]!.id)).toEqual(["q-apple"]);
    });

  it("draws the map open when it is picked, the follow-up folded", () => {
    const { laid } = desk(
      fixture.home([followUps.results, apple]),
      { map, picked: "q-apple" },
      joined(["q-apple", "q-zephium"]),
    );
    expect(laid.nodes.find((node) => node.id === "m:q-apple")?.kind).toBe("map");
    expect(trails(laid.nodes).map((card) => card.thread.moments[0]!.id)).toEqual(["q-zephium"]);
  });
});
