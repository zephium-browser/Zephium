import { vi } from "vitest";
import type { SessionSource, SessionTile } from "$domain/sessions";

export function sessionTile(id: string, state: SessionTile["state"], at: number): SessionTile {
  return {
    id,
    area: "task-a",
    agent: "codex",
    title: id,
    request: "Request " + id,
    model: null,
    folder: "workspace",
    continuity: "new",
    pair: null,
    state,
    retryable: state === "failed",
    reason: state === "failed" ? "Timed out waiting for the agent handshake." : null,
    tail: [{ id: "entry", kind: "command", text: "cargo check", meta: "0", at }],
    ask:
      state === "needs_you"
        ? {
            id: "ask",
            kind: "approval",
            text: "Apply changes?",
            detail: "src/main.rs",
            options: [
              { id: "no", label: "Decline", tone: "neutral" },
              { id: "yes", label: "Approve", tone: "primary" },
            ],
          }
        : null,
    lit: id === "lit",
    startedAt: at,
    updatedAt: at + 252000,
  };
}

export function fixtureSource(
  tiles = [
    sessionTile("boot", "starting", 1),
    sessionTile("work", "working", 2),
    sessionTile("approval", "needs_you", 3),
    sessionTile("lit", "working", 4),
    sessionTile("failure", "failed", 5),
  ],
) {
  return {
    tiles: () => tiles,
    answer: vi.fn(async () => true),
    retry: vi.fn(async () => true),
    stop: vi.fn(async () => true),
    seen: vi.fn(),
    handoff: vi.fn(async () => true),
    loadStart: async () => ({ default: (await import("./SessionSlot.svelte")).default }),
    loadView: async () => ({ default: (await import("./SessionSlot.svelte")).default }),
  } satisfies SessionSource;
}
