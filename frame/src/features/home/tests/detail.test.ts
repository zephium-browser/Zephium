import { describe, expect, it } from "vitest";
import { overlaps, type Rect } from "$shared/canvas";
import { standingDesks } from "$shared/testing/desk-agents";
import { agentLane, deskDays } from "../lib/desk-days";
import { detailAt, detailKeeps, detailOf } from "../lib/detail";
import { layout } from "../lib/layout";
import * as fixture from "./fixtures";

const desk = () => {
  const model = fixture.today();
  const lane = agentLane("a-desks");
  const laid = layout(deskDays(model, [standingDesks()]), model.today.key, {
    expanded: new Set(),
    shown: new Set(),
    open: [lane],
    lead: lane,
    marked: null,
  });
  return { laid, byNode: new Map(laid.nodes.map((node) => [node.id, node])) };
};

describe("the detail card of a selected node", () => {
  it("keeps the node, its parent with the cable between, and the row hanging from it", () => {
    const { laid, byNode } = desk();
    const keep = detailKeeps("gp:a-desks/p2", byNode, laid.parents);
    const boxes = (ids: string[]) => ids.map((id) => byNode.get(id)!.box);
    for (const box of boxes(["gp:a-desks/p2", "g:a-desks", "gv:a-desks/v6", "gv:a-desks/v7"]))
      expect(keep).toContainEqual(box);
    expect(keep).toHaveLength(6);
    expect(detailKeeps("nowhere", byNode, laid.parents)).toEqual([]);
  });

  it("stands clear of all it must keep in sight when there is room", () => {
    const { laid, byNode } = desk();
    const room = { x: -400, y: -400, width: 3000, height: 3000 };
    const card = { width: 300, height: 160 };
    for (const id of ["g:a-desks", "gp:a-desks/p1", "gp:a-desks/p2", "gr:a-desks"]) {
      const keep = detailKeeps(id, byNode, laid.parents);
      const at = detailAt(keep, card, room);
      for (const box of keep) expect(overlaps({ ...at, ...card }, box), id).toBe(false);
    }
  });

  it("draws itself shorter, to scroll, rather than cover what it must keep", () => {
    const self: Rect = { x: 0, y: 0, width: 200, height: 60 };
    const wall: Rect = { x: 212, y: 0, width: 300, height: 300 };
    const room = { x: 0, y: 0, width: 520, height: 300 };
    const at = detailAt([self, wall], { width: 200, height: 400, least: 200 }, room);
    expect(at.height).toBeLessThan(400);
    expect(at.height).toBeGreaterThanOrEqual(200);
    expect(overlaps({ ...at, width: 200 }, self)).toBe(false);
    expect(overlaps({ ...at, width: 200 }, wall)).toBe(false);
  });

  it("stays in the room, and off the selected node when nothing is clear", () => {
    const self: Rect = { x: 200, y: 120, width: 120, height: 60 };
    const room = { x: 0, y: 0, width: 520, height: 300 };
    const card = { width: 150, height: 100 };
    const at = detailAt([self, { x: 0, y: 0, width: 520, height: 300 }], card, room);
    expect(at.x).toBeGreaterThanOrEqual(0);
    expect(at.x + card.width).toBeLessThanOrEqual(520);
    expect(at.y + card.height).toBeLessThanOrEqual(300);
    expect(overlaps({ ...at, ...card }, self)).toBe(false);
  });

  it("folds a long trail into the eight newest steps and keeps the first six sources", () => {
    const { byNode } = desk();
    const request = byNode.get("g:a-desks");
    expect(request?.kind).toBe("agent");
    if (request?.kind !== "agent") return;
    const steps = Array.from({ length: 200 }, (_, at) => ({
      id: `s${at}`,
      part: at % 2 === 0 ? "p1" : "p2",
      text: `Step ${at}`,
    }));
    const sources = Array.from({ length: 64 }, (_, at) => ({
      title: `Source ${at}`,
      host: "example.com",
    }));
    const many = { ...request.request, detail: { ...request.request.detail, steps, sources } };
    expect(detailOf({ ...request, request: many })).toMatchObject({
      earlier: 192,
      steps: steps.slice(-8).map(({ text }) => text),
      sources: sources.slice(0, 6),
    });
    const part = byNode.get("gp:a-desks/p1");
    expect(part?.kind).toBe("part");
    if (part?.kind !== "part") return;
    expect(detailOf({ ...part, request: many })).toMatchObject({
      earlier: 92,
      steps: steps
        .filter((step) => step.part === "p1")
        .slice(-8)
        .map(({ text }) => text),
      sources: [],
    });
  });
});
