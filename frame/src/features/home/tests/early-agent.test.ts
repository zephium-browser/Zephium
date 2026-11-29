import { afterEach, expect, it, vi } from "vitest";
import { deskAgents } from "$domain/desk-agents";
import { fromSnapshot } from "$domain/home";
import { arrivals, cameNear, type Rect } from "$shared/canvas";
import type { DeskAgentResponseV1_Serialize } from "$shared/ipc/bindings";
import { agentPicture } from "$shared/testing/desk-agents";
import raw from "$shared/testing/fixtures/early-desk-agent-snapshots.json?raw";
import { first, snapshot, wireSearch } from "$shared/testing/home-wire";
import { requestSaid } from "../lib/agent";
import { canvasGeometry } from "../lib/canvas-geometry";
import { agentLane, deskDays } from "../lib/desk-days";
import { Front } from "../lib/front.svelte";
import { agentFit, layout, type Laid } from "../lib/layout";
import { ACROSS, EDGE, keepInView, settle } from "../lib/view";

type Snapshot = Extract<DeskAgentResponseV1_Serialize, { kind: "snapshot" }>;
const snapshots: Snapshot[] = JSON.parse(raw);
const firstSnapshot = snapshots[0]!;
const request = firstSnapshot.snapshot.requests[0]!;
const search = wireSearch({
  id: "earlier-search",
  text: "louvre opening hours",
  at: request.at! - 10 * 60_000,
  changes: [first(1, null)],
});
const home = fromSnapshot(snapshot([search]), {}, request.at!);
const baseline = { expanded: new Set<string>(), shown: new Set<string>(), marked: null };

afterEach(async () => {
  await deskAgents.connect(null);
  await deskAgents.follow(null, null);
});

const finite = (box: Rect) =>
  [box.x, box.y, box.width, box.height, box.x + box.width, box.y + box.height].every(
    Number.isFinite,
  );

it("leaves foreign and unknown picture addresses to their owners", () => {
  expect(agentPicture("https://example.invalid/image")).toBeNull();
  expect(agentPicture("zephium-media://localhost/desk/fixture/unknown/page?v=1")).toBeNull();
});

it.each([892, 1280])(
  "lays out Rust's early snapshots over an existing search at %i px",
  async (width) => {
    vi.spyOn(performance, "now").mockReturnValue(0);
    const room = { width, height: 770, top: 72, bottom: 28 };
    const front = new Front();
    const arrived = arrivals();
    const report = vi.fn();
    const geometry = canvasGeometry(report);
    const desk = firstSnapshot.snapshot.desk;
    let reply: Snapshot = {
      ...firstSnapshot,
      snapshot: { ...firstSnapshot.snapshot, running: 0, requests: [] },
    };
    await deskAgents.follow("profile/space", desk);
    await deskAgents.connect({
      call: async (intent) =>
        intent.kind === "read" ? reply : { kind: "admitted", request: request.id },
      watch: () => () => {},
    });
    const controller = deskAgents.current!;
    function scene() {
      const days = deskDays(home, controller.requests);
      front.follow(
        days[0]!.entries[0]!.id,
        new Set(days.flatMap((day) => day.entries.map(({ id }) => id))),
      );
      return layout(days, home.today.key, {
        ...baseline,
        open: front.open,
        lead: front.lead,
        beside: agentFit((width - EDGE * 2) / ACROSS),
      });
    }
    let previous = scene();
    expect(previous.nodes.map(({ kind }) => kind)).toEqual(["lines", "request", "results"]);
    arrived.see(previous.nodes);
    let view = settle(room, previous.lanes[search.id]!);
    expect(await controller.ask(request.text)).toEqual({ kind: "admitted", request: request.id });
    expect(controller.requests).toEqual([]);

    for (const [index, snapshot] of snapshots.entries()) {
      reply = snapshot;
      await controller.refresh();
      expect(controller.requests).toEqual(snapshot.snapshot.requests);
      expect(controller.stale).toBe(false);
      const laid = scene();
      expect(geometry.layout(laid, previous)).toBe(laid);
      arrived.see(laid.nodes);
      const lane = laid.lanes[front.lead!]!;
      const above = laid.nodes
        .filter(({ kind, box }) => kind !== "lines" && box.y + box.height <= lane.reach.y)
        .map(({ box }) => box);
      for (const next of [keepInView(view, lane.head, room), settle(room, lane, above)]) {
        expect([next.x, next.y, next.zoom].every(Number.isFinite)).toBe(true);
        expect(geometry.viewport(next, view)).toBe(next);
      }
      view = settle(room, lane, above);
      previous = laid;

      const visible = laid.nodes.filter(({ kind }) => kind !== "lines");
      expect(visible.map(({ kind }) => kind)).toEqual([
        "agent",
        ...(index >= 2 ? ["part"] : []),
        ...(index >= 3 ? ["visit"] : []),
        "folded",
      ]);
      expect(
        cameNear(
          visible.map(({ id, box: rect }) => ({ id, rect })),
          new Set(),
          view,
          width,
          room.height,
        ),
      ).toEqual(visible.map(({ id }) => id));
      for (const { box } of visible) {
        expect(finite(box)).toBe(true);
        expect(box.width).toBeGreaterThan(0);
        expect(box.height).toBeGreaterThan(0);
        expect(box.x * view.zoom + view.x).toBeGreaterThanOrEqual(0);
        expect(box.y * view.zoom + view.y).toBeGreaterThanOrEqual(room.top);
        expect((box.x + box.width) * view.zoom + view.x).toBeLessThanOrEqual(width);
        expect((box.y + box.height) * view.zoom + view.y).toBeLessThanOrEqual(
          room.height - room.bottom,
        );
      }
      const head = visible[0]!;
      expect(head).toMatchObject({ request: { text: request.text, reply: null } });
      expect(requestSaid(controller.requests[0]!).text).toBe(index === 0 ? "Starting" : "Working");
      if (index === 0)
        expect(visible.map(({ id }) => arrived.motion(id))).toEqual(["base", "base"]);
      if (index === 3) expect(visible[2]).toMatchObject({ visit: { picture: null } });
    }
    expect(report).not.toHaveBeenCalled();
  },
);

it("places a null-dated request before measurement, including a withheld result and empty points", () => {
  const lead = agentLane(request.id);
  const seed = { ...request, at: null };
  const undispatched = { ...seed, state: "not_started" as const };
  const done = {
    ...seed,
    state: "done" as const,
    reply: { headline: "Hours", text: "Check the opening times.", points: [], figures: [] },
    made: [
      {
        id: "hours",
        execution: "one",
        title: "Hours",
        kind: "document" as const,
        summary: "Opening times",
        data: null,
        withheld: "size" as const,
      },
    ],
  };
  const room = { width: 0, height: 0, top: 72, bottom: 28 };
  for (const [one, kinds] of [
    [undispatched, ["folded", "agent", "way"]],
    [done, ["folded", "lines", "agent", "reply", "made"]],
  ] as const) {
    const laid = layout(deskDays(home, [one]), home.today.key, {
      ...baseline,
      open: [lead],
      lead,
      beside: agentFit((room.width - EDGE * 2) / ACROSS),
    });
    expect(laid.nodes.map(({ kind }) => kind)).toEqual(kinds);
    expect(laid.nodes.every(({ box }) => finite(box))).toBe(true);
    const view = settle(room, laid.lanes[lead]!);
    expect([view.x, view.y, view.zoom].every(Number.isFinite)).toBe(true);
  }
});

it("keeps the last good scene and camera, reports once, and accepts recovery", () => {
  const report = vi.fn();
  const guard = canvasGeometry(report);
  const good = layout(deskDays(home, [request]), home.today.key, {
    ...baseline,
    open: [search.id],
    lead: search.id,
  });
  const bad: Laid = {
    ...good,
    nodes: good.nodes.map((node, index) =>
      index === 0 ? { ...node, box: { ...node.box, height: NaN } } : node,
    ),
  };
  const view = { x: 24, y: 48, zoom: 1 };
  expect(guard.layout(bad, good)).toBe(good);
  for (const patch of [{ x: NaN }, { y: Infinity }, { zoom: -Infinity }, { zoom: 0 }]) {
    expect(guard.viewport({ ...view, ...patch }, view)).toBe(view);
  }
  expect(report).toHaveBeenCalledExactlyOnceWith("layout");
  const recovered = { ...good };
  expect(guard.layout(recovered, good)).toBe(recovered);
  const moved = { ...view, x: 50 };
  expect(guard.viewport(moved, view)).toBe(moved);
});
