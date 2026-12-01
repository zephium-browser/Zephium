import { expect, test, vi } from "vitest";
import { flushSync } from "svelte";
import { DeskTasks } from "../index";
import { provideSessionSource, type SessionTile } from "$domain/sessions";
import { environmentSession } from "$domain/work-environment";

test("a registered session changes the live task row and unregistering clears its ask", () => {
  const scope = { profile: "test-profile", space: "test-space", desk: "session-tile" };
  const session = environmentSession(scope.profile, scope.space, scope.desk)!;
  session.snapshot = {
    version: 1,
    id: scope.desk,
    space: scope.space,
    profile: scope.profile,
    lifecycle: "active",
    title: "",
    revision: "1",
    view: { x: 0, y: 0, revision: "1", zoom_milli: 1000, placements: [] },
    areas: [{ id: "a", title: "Review" }],
    elements: [],
  };
  const store = new DeskTasks();
  const tile: SessionTile = {
    id: "s",
    agent: "codex",
    title: "Review",
    request: "Review changes",
    area: "a",
    model: null,
    folder: null,
    continuity: "new",
    state: "needs_you",
    reason: null,
    tail: [],
    ask: {
      id: "question",
      kind: "question",
      text: "Which file?",
      options: [{ id: "file", label: "Notes", tone: "primary" }],
    },
    lit: true,
    pair: null,
    startedAt: 1,
    updatedAt: 2,
  };
  store.follow(scope);
  const off = provideSessionSource({
    tiles: () => [tile],
    answer: vi.fn(),
    stop: vi.fn(),
    seen: vi.fn(),
    handoff: vi.fn(),
    loadView: vi.fn(),
    loadStart: vi.fn(),
  });
  try {
    flushSync();
    expect(store.needsYou).toBe(1);
    expect(store.rows[0]).toMatchObject({
      title: "Review",
      line: "Which file?",
      ask: { kind: "session", session: "s" },
    });
    off();
    flushSync();
    expect(store.needsYou).toBe(0);
    expect(store.rows[0]).toMatchObject({ state: "todo", ask: null });
  } finally {
    off();
    store.stop();
    session.snapshot = null;
  }
});
