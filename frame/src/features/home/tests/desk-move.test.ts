import { expect, it } from "vitest";
import { deskThingKey, desks, type DeskPlacement } from "$domain/desks";
import { overlaps } from "$shared/canvas";
import { lisbon } from "$shared/testing/desk-agents";
import type { HomeModel } from "$domain/home";
import { deskDays } from "../lib/desk-days";
import { reconcile } from "../lib/flow";
import { layout } from "../lib/layout";
import * as fixture from "./fixtures";

const savedPage = {
  kind: "address",
  id: "address",
  page: "saved",
  at: 0,
  host: "example.com",
  title: "Page",
  icon: null,
  tab: null,
  picture: null,
} as const;
const point = { x: 40, y: 8 };
const place =
  (points: Record<string, DeskPlacement>) => (thing: Parameters<typeof deskThingKey>[0]) =>
    points[deskThingKey(thing)];
const model = (source: HomeModel): HomeModel => ({
  ...source,
  today: { ...source.today, entries: [...source.today.entries, savedPage] },
});
function draw(home: HomeModel, points: Record<string, DeskPlacement>, open = true, step = 1) {
  return layout(deskDays(model(home), [{ ...lisbon(step), at: fixture.NOW }]), home.today.key, {
    expanded: new Set(),
    shown: new Set(),
    marked: null,
    lead: null,
    open: open ? ["q-stripe", "agent:a-lisbon"] : [],
    placement: place(points),
  });
}

it("keeps placed heads through growth, folding, and a new neighbour", () => {
  const points = {
    "s:q-stripe": { x: 420, y: -150 },
    "g:a-lisbon": { x: -200, y: 440 },
    "page:saved": point,
  };
  const early = draw(fixture.home([fixture.large()]), points);
  const grown = draw(fixture.openedPages(), points, true, 5);
  const folded = draw(fixture.home([fixture.grinders(), fixture.large()]), points, false, 5);
  for (const desk of [early, grown, folded]) {
    for (const [id, spot] of Object.entries(points)) {
      const root = reconcile(desk, [], new Map(), []).find((node) => node.id === id);
      expect(root?.position).toEqual(spot);
    }
  }
  expect(grown.nodes.length).toBeGreaterThan(early.nodes.length);
  expect(folded.lanes["q-stripe"]?.nodes).toHaveLength(1);
});

it("reflows automatic lanes around placed extents and permits placed things to overlap", () => {
  const home = fixture.home([fixture.large(), fixture.raycast()]);
  const automatic = draw(home, {});
  const points = { "s:q-stripe": point, "page:saved": point };
  const arranged = draw(home, points);
  const search = arranged.lanes["q-stripe"]!;
  const page = arranged.lanes.address!;
  expect(overlaps(search.box, page.box)).toBe(true);
  expect(overlaps(arranged.lanes["q-raycast"]!.box, search.box)).toBe(false);
  expect(overlaps(arranged.lanes["agent:a-lisbon"]!.box, search.box)).toBe(false);
  expect(arranged.lanes["agent:a-lisbon"]!.box).not.toEqual(automatic.lanes["agent:a-lisbon"]!.box);
});

it("tidy releases a thing to its original automatic lane", async () => {
  const home = fixture.home([fixture.large(), fixture.raycast()]);
  const automatic = draw(home, {}).lanes["q-stripe"];
  const saved = { "s:q-stripe": { x: -500, y: 4000 } };
  const tidy = async () => {
    delete (saved as Partial<typeof saved>)["s:q-stripe"];
    return { ok: true } as const;
  };
  desks.connectPlacement(() => ({
    placement: place(saved),
    place: async () => ({ ok: true }),
    tidy,
    things: () => [],
    add: async () => ({ ok: true }),
    remove: async () => ({ ok: true }),
  }));
  try {
    const desk = desks.placements("tidy");
    const one = { search: "q-stripe" };
    expect(draw(home, saved).lanes["q-stripe"]?.box).not.toEqual(automatic?.box);
    expect(desk.tidy([one])).toBe(true);
    await Promise.resolve();
    expect(desk.placement(one)).toBeUndefined();
    expect(draw(home, saved).lanes["q-stripe"]).toEqual(automatic);
  } finally {
    desks.connectPlacement(null);
  }
});

it("keeps Flow identities across fold and reuses unchanged nodes", () => {
  const home = fixture.home([fixture.large()]);
  const open = draw(home, {});
  const nodes = reconcile(open, [], new Map(), []);
  const repeated = reconcile(draw(fixture.home([fixture.large()]), {}), nodes, new Map(), []);
  expect(repeated).toHaveLength(nodes.length);
  repeated.forEach((node, i) => expect(node).toBe(nodes[i]));
  const folded = reconcile(draw(home, {}, false), nodes, new Map(), []);
  for (const id of ["s:q-stripe", "g:a-lisbon", "page:saved"]) {
    expect(nodes.find((node) => node.id === id)).toBeDefined();
    expect(folded.find((node) => node.id === id)).toBeDefined();
  }
  expect(nodes.find((node) => node.id === "r:q-stripe")?.parentId).toBe("s:q-stripe");
  expect(nodes.find((node) => node.id === "l:q-stripe")?.parentId).toBe("s:q-stripe");
});
