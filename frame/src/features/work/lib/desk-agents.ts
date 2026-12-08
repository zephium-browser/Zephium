import type { SessionAgent, SessionLink, SessionTile } from "$domain/sessions";
import { freeSpot, type Point, type Rect } from "$shared/canvas";
import * as m from "$shared/i18n/messages";
import type { CanvasLink } from "./canvas-model";

/** An agent on the desk: one size, so it reads at 60% and lays out like a trail card. */
export const AGENT_CARD = { width: 296, height: 196 } as const;
const PREFIX = "desk-agent:";

export const agentCardId = (session: string) => `${PREFIX}${session}`;
export const agentOfCard = (id: string) => (id.startsWith(PREFIX) ? id.slice(PREFIX.length) : null);

export type AgentProvider = "open_ai" | "anthropic" | "google" | "compatible";
export function agentProvider(agent: SessionAgent): AgentProvider | null {
  switch (agent) {
    case "codex":
      return "open_ai";
    case "claude_code":
      return "anthropic";
    case "gemini":
      return "google";
    case "acp":
      return "compatible";
    default:
      return null;
  }
}

export function agentName(agent: SessionAgent) {
  switch (agent) {
    case "codex":
      return m.work_agent_codex();
    case "claude_code":
      return m.work_agent_claude();
    case "gemini":
      return m.work_agent_gemini();
    case "zephium":
      return m.work_agent_zephium();
    default:
      return m.desk_agent_other();
  }
}

/** How long it has been at it, in the fewest words. */
export function elapsed(since: number, now: number) {
  if (!since || now < since) return "";
  const minutes = Math.floor((now - since) / 60_000);
  if (minutes < 1) return m.desk_agent_now();
  if (minutes < 60) return m.desk_agent_minutes({ count: minutes });
  return m.desk_agent_hours({ count: Math.floor(minutes / 60) });
}

/** The round a session stands in: its back line's, else its pair's. */
export function agentRound(tile: SessionTile, links: readonly SessionLink[]) {
  const line = links.find((link) => link.back && (link.from === tile.id || link.to === tile.id));
  if (line && line.round > 0) return { round: line.round, limit: line.limit };
  return tile.pair ? { round: tile.pair.round, limit: tile.pair.limit } : null;
}

/** A command as typed, not the shell that ran it; words without their markup. */
function spoken(kind: SessionTile["tail"][number]["kind"], text: string) {
  const line = text.replace(/\s+/gu, " ").trim();
  if (kind === "command") return line.replace(/^(?:\S*\/)?(?:ba|z)?sh -l?c (["'])(.*)\1$/u, "$2");
  return line
    .replace(/!?\[([^\]]*)\]\([^)]*\)/gu, "$1")
    .replace(/`([^`]*)`/gu, "$1")
    .replace(/(\*\*|__)(.+?)\1/gu, "$2")
    .replace(/^#{1,6} /u, "");
}

/** The last few lines of work, newest last, each one line of words. */
export function liveLines(tile: SessionTile, count = 3) {
  return tile.tail
    .map((entry) => ({ ...entry, text: spoken(entry.kind, entry.text) }))
    .filter((entry) => entry.text && entry.kind !== "thinking")
    .slice(-count);
}

const TESTS =
  /\b(?:test|tests|vitest|jest|pytest|nextest|mocha|rspec|phpunit|ctest|xctest|playwright)\b/iu;

/**
 * The parts of the work worth a glance besides the current step: the file it
 * last edited and the tests it last ran, newest last.
 */
export function cardParts(tile: SessionTile, step: string | null) {
  const lines = liveLines(tile, 6).filter((entry) => entry.id !== step);
  const edit = lines.findLast((entry) => entry.kind === "diff");
  const test = lines.findLast((entry) => entry.kind === "command" && TESTS.test(entry.text));
  return [edit, test]
    .filter((entry) => !!entry)
    .sort((one, two) => one.at - two.at)
    .map((entry) => ({
      id: entry.id,
      kind: entry.kind as "diff" | "command",
      text: entry.kind === "diff" ? edited(entry.text) : entry.text,
    }));
}

/** "Edited src/a/b.ts" says the file's name. */
function edited(text: string) {
  const path = text.replace(/^Edited\s+/u, "");
  return path.slice(Math.max(path.lastIndexOf("/"), path.lastIndexOf("\\")) + 1) || path;
}

/**
 * Where a new agent lands: the free room nearest the middle of the view, clear
 * of everything already on the desk, as a top-left corner.
 */
export function landing(near: { x: number; y: number }, taken: readonly Rect[]) {
  const centre = freeSpot(near, AGENT_CARD, taken);
  return {
    x: Math.round(centre.x - AGENT_CARD.width / 2),
    y: Math.round(centre.y - AGENT_CARD.height / 2),
  };
}

/** The desk's lines between its agents, as the canvas draws them. */
export function cableLinks(
  links: readonly SessionLink[],
  shown: ReadonlySet<string>,
  data: (link: SessionLink) => NonNullable<CanvasLink["cable"]>,
): CanvasLink[] {
  return links.flatMap((link) => {
    const source = agentCardId(link.from);
    const target = agentCardId(link.to);
    return shown.has(link.from) && shown.has(link.to)
      ? [{ id: `cable:${link.id}`, source, target, kind: "cable" as const, cable: data(link) }]
      : [];
  });
}

/** An orthogonal line moved `by` to its right-hand side, its corners kept square. */
export function sideOf(points: readonly Point[], by: number): Point[] {
  const runs: ({ level: true; y: number } | { level: false; x: number })[] = [];
  for (let at = 1; at < points.length; at++) {
    const a = points[at - 1]!;
    const b = points[at]!;
    if (a.x === b.x && a.y === b.y) continue;
    runs.push(
      a.y === b.y
        ? { level: true, y: a.y + by * Math.sign(b.x - a.x) }
        : { level: false, x: a.x - by * Math.sign(b.y - a.y) },
    );
  }
  const first = points[0]!;
  const last = points.at(-1)!;
  if (!runs.length) return [first, last];
  const end = (point: Point, run: (typeof runs)[number]) =>
    run.level ? { x: point.x, y: run.y } : { x: run.x, y: point.y };
  const out = [end(first, runs[0]!)];
  for (let at = 1; at < runs.length; at++) {
    const a = runs[at - 1]!;
    const b = runs[at]!;
    if (a.level === b.level) continue;
    out.push(
      a.level ? { x: (b as { x: number }).x, y: a.y } : { x: a.x, y: (b as { y: number }).y },
    );
  }
  out.push(end(last, runs.at(-1)!));
  return out;
}

/** The point halfway along a line. */
export function halfway(points: readonly Point[]): Point {
  const lengths = points.slice(1).map((point, at) => {
    const from = points[at]!;
    return Math.hypot(point.x - from.x, point.y - from.y);
  });
  let left = lengths.reduce((sum, length) => sum + length, 0) / 2;
  for (let at = 0; at < lengths.length; at++) {
    const length = lengths[at]!;
    if (left <= length && length > 0) {
      const a = points[at]!;
      const b = points[at + 1]!;
      return { x: a.x + ((b.x - a.x) * left) / length, y: a.y + ((b.y - a.y) * left) / length };
    }
    left -= length;
  }
  return points[0] ?? { x: 0, y: 0 };
}
