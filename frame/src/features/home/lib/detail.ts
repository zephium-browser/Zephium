import { overlaps, type Rect } from "$shared/canvas";
import * as m from "$shared/i18n/messages";
import type { HomeNode } from "./layout";
import { duration, partSaid, requestSaid } from "./agent";

/** What a selected node of the agent's work holds beyond its face: never drawn on the desk itself. */
export type Detail = {
  kind: string;
  title: string;
  note: string | null;
  /** The trail, newest last, cut to its last steps. */
  steps: readonly string[];
  /** Steps before those listed. */
  earlier: number;
  sources: readonly { title: string; host: string }[];
  /** Model, time and cost, in one line. */
  usage: string | null;
};

const STEPS = 8;
const SOURCES = 6;

/** The detail card of a selected node, or null when it has none to show. */
export function detailOf(node: HomeNode): Detail | null {
  if (node.kind === "agent") {
    const { detail } = node.request;
    const steps = detail.steps.map((step) => step.text);
    return {
      kind: m.agent_hover_request(),
      title: node.request.text,
      note: requestSaid(node.request).text,
      steps: steps.slice(-STEPS),
      earlier: Math.max(0, steps.length - STEPS),
      sources: detail.sources.slice(0, SOURCES),
      usage: detail.model
        ? [
            m.agent_detail_model({ model: detail.model, time: duration(detail.seconds) }),
            detail.cost,
          ]
            .filter(Boolean)
            .join(" · ")
        : null,
    };
  }
  if (node.kind === "part") {
    const steps = node.request.detail.steps
      .filter((step) => step.part === node.part.id)
      .map((step) => step.text);
    const visits = node.part.visits.map((visit) =>
      visit.kind === "search" ? `“${visit.title}”` : `${visit.title} · ${visit.host}`,
    );
    const listed = steps.length ? steps : visits;
    return {
      kind: m.agent_hover_part(),
      title: node.part.title,
      note: [partSaid(node.part).text, ...node.part.found.map((found) => found.text)].join(" · "),
      steps: listed.slice(-STEPS),
      earlier: Math.max(0, listed.length - STEPS),
      sources: [],
      usage: null,
    };
  }
  if (node.kind === "reply" && node.request.reply)
    return {
      kind: m.agent_hover_reply(),
      title: node.request.reply.headline,
      note: node.request.reply.text,
      steps: [],
      earlier: 0,
      sources: node.request.detail.sources.slice(0, SOURCES),
      usage: null,
    };
  return null;
}

type Box = Rect;

/**
 * What a detail card must leave in sight: the selected node, the node it
 * hangs from with the cable between them, and what hangs from it with the
 * cable out to that.
 */
export function detailKeeps(
  id: string,
  nodes: ReadonlyMap<string, { box: Box }>,
  parents: ReadonlyMap<string, string>,
): Box[] {
  const self = nodes.get(id)?.box;
  if (!self) return [];
  const keep: Box[] = [self];
  const parent = nodes.get(parents.get(id) ?? "")?.box;
  if (parent) {
    keep.push(parent);
    const from = parent.x + parent.width;
    if (self.x > from)
      keep.push({
        x: from,
        y: Math.min(parent.y, self.y),
        width: self.x - from,
        height:
          Math.max(parent.y + parent.height, self.y + self.height) - Math.min(parent.y, self.y),
      });
  }
  const kids = (of: string) => [...parents].filter(([, up]) => up === of).map(([child]) => child);
  // A lone child heads a row (a part's pages): the whole row hangs from it.
  const row = kids(id);
  for (let next = row; next.length === 1 && row.length <= 64;) {
    next = kids(next[0]!);
    if (next.length === 1) row.push(next[0]!);
  }
  const children = row.flatMap((child) => nodes.get(child)?.box ?? []);
  keep.push(...children);
  const right = self.x + self.width;
  const after = children.filter((box) => box.x >= right);
  if (after.length) {
    const top = Math.min(self.y, ...after.map((box) => box.y));
    const foot = Math.max(self.y + self.height, ...after.map((box) => box.y + box.height));
    keep.push({
      x: right,
      y: top,
      width: Math.min(...after.map((box) => box.x)) - right,
      height: foot - top,
    });
  }
  return keep;
}

const overlap = (a: Box, b: Box) =>
  Math.max(0, Math.min(a.x + a.width, b.x + b.width) - Math.max(a.x, b.x)) *
  Math.max(0, Math.min(a.y + a.height, b.y + b.height) - Math.max(a.y, b.y));

/**
 * Where the card stands, in the room's pixels, and how tall it may be drawn:
 * beside, under or over what it describes, wherever it covers none of what
 * must stay in sight, shortened (it scrolls) down to `least` to find such a
 * place; failing that, at full height wherever it covers least of the
 * selected node itself.
 */
export function detailAt(
  keep: readonly Box[],
  card: { width: number; height: number; least?: number },
  room: Box,
): { x: number; y: number; height: number } {
  const self = keep[0];
  const tall = Math.min(card.height, room.height);
  if (!self) return { x: room.x, y: room.y, height: tall };
  const GAP = 12;
  const right = Math.max(...keep.map((box) => box.x + box.width));
  const foot = Math.max(...keep.map((box) => box.y + box.height));
  const tries = (height: number) =>
    [
      { x: self.x + self.width + GAP, y: self.y },
      { x: self.x, y: self.y + self.height + GAP },
      { x: right + GAP, y: self.y },
      { x: self.x, y: foot + GAP },
      { x: self.x - card.width - GAP, y: self.y },
      { x: self.x, y: self.y - height - GAP },
    ].map((at) => ({
      x: Math.min(Math.max(at.x, room.x), room.x + room.width - card.width),
      y: Math.min(Math.max(at.y, room.y), room.y + room.height - height),
      height,
    }));
  const box = (at: { x: number; y: number; height: number }) => ({ ...at, width: card.width });
  for (let height = tall; ; height -= 40) {
    const fit = Math.max(height, Math.min(card.least ?? tall, tall));
    const clear = tries(fit).find((at) => !keep.some((one) => overlaps(box(at), one)));
    if (clear) return clear;
    if (fit <= Math.min(card.least ?? tall, tall)) break;
  }
  const covers = (at: { x: number; y: number; height: number }) =>
    keep.reduce((sum, one) => sum + overlap(box(at), one), 0);
  return tries(tall).reduce((best, at) => {
    const mine = overlap(box(at), self);
    const theirs = overlap(box(best), self);
    return mine < theirs || (mine === theirs && covers(at) < covers(best)) ? at : best;
  });
}
