import { describe, expect, it } from "vitest";
import { overlaps } from "$shared/canvas";
import type { AgentRequest } from "$domain/desk-agents";
import {
  cart,
  lisbon,
  LISBON_LENGTH,
  many,
  standingDesks,
  stopped,
} from "$shared/testing/desk-agents";
import { agentLane, deskDays } from "../lib/desk-days";
import {
  AGENT_SPAN,
  MADE,
  PARTS,
  VISITS,
  drawnVisits,
  layout,
  requestLines,
  type Laid,
} from "../lib/layout";
import * as fixture from "./fixtures";

const lay = (requests: AgentRequest[], open: string[] = [], expanded: string[] = []): Laid => {
  const model = fixture.today();
  const lead = open[0] ?? null;
  return layout(deskDays(model, requests), model.today.key, {
    expanded: new Set(expanded),
    shown: new Set(),
    open,
    lead,
    marked: null,
  });
};
const solid = (desk: Laid) => desk.nodes.filter((node) => node.kind !== "lines");

describe("a request to the agent on the desk", () => {
  it("never moves what is drawn as a step arrives", () => {
    let before = new Map<string, string>();
    for (let step = 1; step <= LISBON_LENGTH; step++) {
      const desk = lay([lisbon(step)], [agentLane("a-lisbon")]);
      const own = new Set(desk.lanes[agentLane("a-lisbon")]!.nodes);
      const now = new Map(
        solid(desk)
          .filter((node) => own.has(node.id))
          .map((node) => [node.id, JSON.stringify(node.box)]),
      );
      for (const [id, box] of now)
        if (before.has(id)) expect([id, box]).toEqual([id, before.get(id)]);
      before = now;
    }
  });

  it("lays its parts, pages and result apart, within its span, and all of it keyable", () => {
    const desk = lay([standingDesks()], [agentLane("a-desks")]);
    const nodes = solid(desk);
    for (const a of nodes)
      for (const b of nodes)
        if (a !== b) expect(overlaps(a.box, b.box), `${a.id} × ${b.id}`).toBe(false);
    const lane = desk.lanes[agentLane("a-desks")]!;
    expect(lane.box.x + lane.box.width).toBeLessThanOrEqual(AGENT_SPAN);
    // Reopened, a finished request shows its result first.
    expect(lane.first).toBe("gr:a-desks");
    expect(lane.focus).toBeDefined();
    expect(lane.focus!.x).toBeGreaterThan(lane.box.x + lane.box.width / 2);
    const ids = new Set(desk.stops.map((stop) => stop.id));
    for (const stop of desk.stops)
      for (const to of Object.values(stop.moves))
        expect(ids.has(to), `${stop.id} → ${to}`).toBe(true);
  });

  it("stays readable at sixteen parts by folding parts, pages and made things", () => {
    const folded = lay([many()], [agentLane("a-many")]);
    expect(solid(folded).filter((node) => node.kind === "part")).toHaveLength(PARTS);
    expect(solid(folded).filter((node) => node.kind === "made")).toHaveLength(MADE);
    expect(folded.nodes.find((node) => node.id === "gp:a-many/more")).toMatchObject({ count: 10 });
    expect(solid(folded).filter((node) => node.kind === "visit")).toHaveLength(PARTS * VISITS);
    const open = lay([many()], [agentLane("a-many")], ["agent/a-many", "made/a-many"]);
    expect(solid(open).filter((node) => node.kind === "part")).toHaveLength(16);
    expect(solid(open).filter((node) => node.kind === "made")).toHaveLength(10);
  });

  it("draws the first pages and the newest past them, and counts the rest", () => {
    const visits = standingDesks().parts[0]!.visits;
    const drawn = drawnVisits(visits);
    expect(drawn.shown.map((one) => one.id)).toEqual(["v1", "v2", "v5"]);
    expect(drawn.more).toBe(2);
  });

  it("hangs the one ask under the request, with the keyboard on its first choice", () => {
    const desk = lay([cart()], [agentLane("a-cart")]);
    const ask = desk.nodes.find((node) => node.kind === "ask")!;
    const request = desk.nodes.find((node) => node.id === "g:a-cart")!;
    expect(ask.box.y).toBeGreaterThanOrEqual(request.box.y + request.box.height);
    expect(ask.box.x + ask.box.width).toBe(request.box.x + request.box.width);
    expect(desk.lanes[agentLane("a-cart")]!.first).toBe("gk:a-cart/k1/deny");
    const settled = lay([cart("allowed")], [agentLane("a-cart")]);
    expect(settled.stops.some((stop) => stop.id.startsWith("gk:"))).toBe(false);
  });

  it("offers one way on from how it ended", () => {
    const desk = lay([stopped()], [agentLane("a-stopped")]);
    expect(desk.stops.find((stop) => stop.id === "gw:a-stopped")?.activate).toEqual({
      kind: "way",
      request: "a-stopped",
    });
  });

  it("gives a request up to three lines and keeps its words", () => {
    expect(requestLines("plan a trip")).toBe(1);
    expect(requestLines("find me three standing desks")).toBe(2);
    expect(requestLines("x".repeat(400))).toBe(3);
    const desk = lay([standingDesks()], [agentLane("a-desks")]);
    const own = desk.nodes.find((node) => node.id === "g:a-desks")!;
    const short = lay([{ ...standingDesks(), text: "desks" }], [agentLane("a-desks")]);
    const one = short.nodes.find((node) => node.id === "g:a-desks")!;
    expect(own.box.height).toBeGreaterThan(one.box.height);
  });

  it("runs the band only along the cable to the page the agent is on now", () => {
    const lines = (request: AgentRequest) =>
      lay([request], [agentLane(request.id)])
        .nodes.filter((node) => node.kind === "lines")
        .flatMap((node) => node.lines);
    const working = lines(lisbon(7));
    const live = working.filter((line) => line.state === "live");
    expect(live.length).toBeGreaterThan(0);
    expect(working.filter((line) => line.band?.phase === "on")).toHaveLength(live.length);
    expect(working.some((line) => line.band?.phase === "in")).toBe(true);
    expect(lines(lisbon()).some((line) => line.band || line.state === "live")).toBe(false);
    // Waiting on the person, nothing travels.
    expect(lines(cart()).some((line) => line.band)).toBe(false);
  });

  it("folds every request but the one open to a trail line that opens it", () => {
    const desk = lay([lisbon(), standingDesks()], [agentLane("a-lisbon")]);
    const line = desk.stops.find((stop) => stop.id === "g:a-desks");
    expect(desk.nodes.find((node) => node.id === "gc:a-desks")?.kind).toBe("agentFolded");
    expect(line?.activate).toEqual({ kind: "open", search: agentLane("a-desks") });
  });
});

describe("the desk's days with the agent among the searches", () => {
  it("sets requests among searches by when they were asked, newest first", () => {
    const model = fixture.today();
    const at = new Date(`${model.today.key}T23:59:00`).getTime();
    const days = deskDays(model, [
      { ...standingDesks(), at },
      { ...stopped(), at: at - 30 * 86_400_000 },
    ]);
    expect(days[0]!.key).toBe(model.today.key);
    expect(days[0]!.entries[0]).toMatchObject({ kind: "agent", id: agentLane("a-desks") });
    expect(days.at(-1)!.entries.some((entry) => entry.id === agentLane("a-stopped"))).toBe(true);
    expect(deskDays(model, [])).toEqual([model.today, ...model.earlier]);
  });
});
