import type { Point, Rect } from "$shared/canvas";

export const CARD = { rest: 300, warm: 600, leave: 180, prefetch: 600 } as const;

export type CardState =
  | { mode: "idle"; last: number }
  | { mode: "resting"; node: string; since: number; last: number }
  | { mode: "shown"; node: string; at: number; card: boolean; last: number }
  | { mode: "leaving"; node: string; since: number; at: number; from: Point | null; last: number };

export type CardEvent =
  | { kind: "enter"; node: string }
  | { kind: "show"; node: string }
  | { kind: "leave"; node: string; at?: Point }
  | { kind: "card"; inside: boolean }
  | { kind: "move"; at: Point; card: Rect | null }
  | { kind: "tick" }
  | { kind: "hide" };

export const IDLE: CardState = { mode: "idle", last: -Infinity };

/** Inside the triangle from where the pointer left toward the card's near edge. */
export function inCorridor(from: Point, at: Point, card: Rect): boolean {
  const edge = from.x <= card.x + card.width / 2 ? card.x : card.x + card.width;
  const a = from;
  const b = { x: edge, y: card.y };
  const c = { x: edge, y: card.y + card.height };
  const side = (p: Point, q: Point, r: Point) =>
    (q.x - p.x) * (r.y - p.y) - (q.y - p.y) * (r.x - p.x);
  const d1 = side(a, b, at);
  const d2 = side(b, c, at);
  const d3 = side(c, a, at);
  const negative = d1 < 0 || d2 < 0 || d3 < 0;
  const positive = d1 > 0 || d2 > 0 || d3 > 0;
  return !(negative && positive);
}

/** The node whose card is on show. */
export const shownNode = (state: CardState): string | null =>
  state.mode === "shown" || state.mode === "leaving" ? state.node : null;

/** When the state next changes by itself, if it does. */
export function due(state: CardState): number | null {
  if (state.mode === "resting") return state.since + CARD.rest;
  if (state.mode === "leaving") return state.since + CARD.leave;
  return null;
}

/**
 * The hover card's timing: shown once the pointer or the keyboard rests on a
 * node, at once while one was just shown, kept while the pointer crosses to
 * it, and gone a moment after both are left. Pure, so time is given.
 */
export function step(state: CardState, event: CardEvent, now: number): CardState {
  const showing = shownNode(state);
  switch (event.kind) {
    case "enter": {
      if (showing === event.node && state.mode === "shown") return state;
      if (showing !== null || now - state.last < CARD.warm)
        return {
          mode: "shown",
          node: event.node,
          at: showing === event.node && state.mode === "leaving" ? state.at : now,
          card: false,
          last: state.last,
        };
      if (state.mode === "resting" && state.node === event.node) return state;
      return { mode: "resting", node: event.node, since: now, last: state.last };
    }
    case "show":
      return { mode: "shown", node: event.node, at: now, card: false, last: state.last };
    case "leave":
      if (state.mode === "resting" && state.node === event.node)
        return { mode: "idle", last: state.last };
      if (state.mode === "shown" && state.node === event.node && !state.card)
        return { ...leaving(state, now), from: event.at ?? null };
      return state;
    case "card":
      if (event.inside && showing !== null)
        return {
          mode: "shown",
          node: showing,
          at: state.mode === "shown" || state.mode === "leaving" ? state.at : now,
          card: true,
          last: state.last,
        };
      if (!event.inside && state.mode === "shown") return { ...leaving(state, now), from: null };
      return state;
    case "move":
      if (
        state.mode === "leaving" &&
        state.from &&
        event.card &&
        inCorridor(state.from, event.at, event.card)
      )
        return { ...state, since: now };
      return state;
    case "tick":
      if (state.mode === "resting" && now >= state.since + CARD.rest)
        return { mode: "shown", node: state.node, at: now, card: false, last: state.last };
      if (state.mode === "leaving" && now >= state.since + CARD.leave)
        return { mode: "idle", last: now };
      return state;
    case "hide":
      return { mode: "idle", last: showing !== null ? now : state.last };
  }
}

function leaving(state: Extract<CardState, { mode: "shown" }>, now: number) {
  return { mode: "leaving" as const, node: state.node, since: now, at: state.at, last: state.last };
}
