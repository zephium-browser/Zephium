import { expect, test, vi } from "vitest";
import { provideSessionSource, sessions, type SessionSource, type SessionTile } from "../index";

test("registrations forward the exact scope and a stale cleanup cannot remove a replacement", () => {
  const empty = sessions.tiles("p", "d");
  expect(sessions.source).toBeNull();
  expect(empty).toEqual([]);
  const tiles: readonly SessionTile[] = [
    {
      id: "s",
      area: "a",
      agent: "codex",
      title: "Review",
      request: "Check edits",
      model: null,
      folder: null,
      continuity: "new",
      pair: { role: "reviewer", round: 1, limit: 3 },
      state: "working",
      reason: null,
      tail: [],
      ask: null,
      lit: true,
      startedAt: 1,
      updatedAt: 2,
    },
  ];
  const source = {
    tiles: vi.fn(() => tiles),
    answer: vi.fn(),
    stop: vi.fn(),
    seen: vi.fn(),
    handoff: vi.fn(),
    loadView: vi.fn(),
    loadStart: vi.fn(),
    loadContinue: vi.fn(),
  } satisfies SessionSource;
  const first = provideSessionSource(source);
  const second = provideSessionSource(source);
  try {
    first();
    expect(sessions.source).toBe(source);
    expect(sessions.tiles("profile", "desk")).toBe(tiles);
    expect(source.tiles).toHaveBeenCalledExactlyOnceWith("profile", "desk");
    expect(source.loadStart).not.toHaveBeenCalled();
    expect(source.loadView).not.toHaveBeenCalled();
  } finally {
    second();
    second();
  }
  expect(sessions.source).toBeNull();
  expect(sessions.tiles("p2", "d2")).toBe(empty);
});
