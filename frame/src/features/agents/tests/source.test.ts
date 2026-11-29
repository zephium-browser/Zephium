import { expect, test, vi } from "vitest";
import type { AgentTransport } from "$domain/agent-sessions";
import { sessions } from "$domain/sessions";
import {
  agentDesk,
  agentNeed,
  agentScope,
  agentSession,
  reviewerSession,
} from "$shared/testing/agent-sessions";
import { installAgentSessions } from "../index";
import "../components/session-source";
import { transportFixture } from "./transport-fixture";

vi.mock("$domain/tabs", () => ({
  tabs: {
    activeSpaceId: () => "space-one",
    selectedDeskId: () => "desk-one",
    profile: () => ({ id: "profile-one", kind: "named" }),
  },
}));

test("projects only the selected desk and retains native approval IDs", async () => {
  const answer = vi.fn<AgentTransport["answer"]>().mockResolvedValue();
  const stop = vi.fn<AgentTransport["stop"]>().mockRejectedValue("busy");
  const resolveHandoff = vi.fn<AgentTransport["resolveHandoff"]>().mockResolvedValue({
    source: { session: agentSession.session, source: { kind: "turn", turn: "turn-one" } },
    provider: agentSession.provider,
    task: agentSession.task,
    folder_display: agentSession.folder_display,
    excerpt: "The finished result",
    diff: null,
    files: [],
  });
  const send = vi.fn<AgentTransport["send"]>();
  const client = transportFixture({
    subscribe: (scope, handlers) => {
      handlers.sessions({
        space: scope.space,
        sessions: [
          agentSession,
          {
            ...reviewerSession,
            state: { kind: "ready", value: { awake: true } },
            attention_reason: "finished",
          },
        ],
      });
      handlers.needs({
        space: scope.space,
        items: [{ ...agentNeed, task: "other-task", request: "other-request" }, agentNeed],
      });
      return () => {};
    },
    answer,
    stop,
    resolveHandoff,
    send,
  });
  const dispose = installAgentSessions(client, () => [{ area: "area-one", task: "task-one" }]);
  try {
    await vi.dynamicImportSettled();
    expect(sessions.source).not.toBeNull();
    const source = sessions.source!;
    expect(sessions.tiles("different-profile", agentDesk)).toEqual([]);
    expect(sessions.tiles(agentScope.profile, "different-desk")).toEqual([]);
    expect(sessions.tiles(agentScope.profile, agentDesk)[0]).toMatchObject({
      id: agentSession.session,
      area: "area-one",
      agent: "codex",
      request: "Review the original parser",
      startedAt: Date.parse("2026-11-28T11:00:00Z"),
      tail: [
        {
          id: "item-one",
          kind: "message",
          text: "Check the parser",
          at: Date.parse("2026-11-28T12:00:00Z"),
        },
      ],
      lit: true,
      state: "needs_you",
      ask: {
        id: agentNeed.request,
        options: [
          { id: "cancel", tone: "neutral" },
          { id: "acceptWithExecpolicyAmendment", tone: "primary" },
          { id: "accept", tone: "primary" },
        ],
      },
    });
    expect(
      sessions
        .tiles(agentScope.profile, agentDesk)
        .find((tile) => tile.id === reviewerSession.session)?.state,
    ).toBe("done");
    expect(await source.answer(agentSession.session, "other-request", "accept")).toBe(false);
    expect(await source.answer(agentSession.session, agentNeed.request, "Allow once")).toBe(false);
    expect(answer).not.toHaveBeenCalled();
    expect(await source.answer(agentSession.session, agentNeed.request, "accept")).toBe(true);
    expect(answer).toHaveBeenCalledExactlyOnceWith(agentSession.session, agentNeed.request, {
      kind: "option",
      native: "accept",
    });
    expect(await source.stop(agentSession.session)).toBe(false);

    expect(
      await source.handoff(reviewerSession.session, { kind: "session", session: "outside" }),
    ).toBe(false);
    expect(
      await source.handoff(reviewerSession.session, {
        kind: "session",
        session: agentSession.session,
      }),
    ).toBe(true);
    expect(resolveHandoff).toHaveBeenCalledExactlyOnceWith(reviewerSession.session, {
      session: agentSession.session,
    });
    expect(send).not.toHaveBeenCalled();
  } finally {
    dispose?.();
  }
});

test("does not expose session actions without an agent transport", () => {
  expect(installAgentSessions()).toBeUndefined();
  expect(sessions.source).toBeNull();
});

test("disposing a pending installation avoids subscribing to the transport", async () => {
  const subscribe = vi.fn(() => () => {});
  const dispose = installAgentSessions(transportFixture({ subscribe }));
  dispose?.();
  await vi.dynamicImportSettled();
  expect(subscribe).not.toHaveBeenCalled();
  expect(sessions.source).toBeNull();
});

test("a handshake timeout projects the failed step and retries only within the current scope", async () => {
  const restart = vi.fn<AgentTransport["restart"]>().mockResolvedValue();
  const failed = {
    ...agentSession,
    state: { kind: "failed", value: { kind: "handshake_timeout" } },
    failure: { kind: { kind: "handshake_timeout" }, action: "restart", message: "" },
  } as const;
  const client = transportFixture({
    restart,
    subscribe(scope, handlers) {
      handlers.sessions({ space: scope.space, sessions: [failed] });
      return () => {};
    },
  });
  const dispose = installAgentSessions(client, () => [{ area: "area-one", task: "task-one" }]);
  try {
    await vi.dynamicImportSettled();
    expect(sessions.tiles(agentScope.profile, agentDesk)[0]).toMatchObject({
      state: "failed",
      retryable: true,
      reason: "Timed out waiting for the agent handshake.",
    });
    expect(await sessions.source?.retry?.("outside")).toBe(false);
    expect(await sessions.source?.retry?.(failed.session)).toBe(true);
    expect(restart).toHaveBeenCalledExactlyOnceWith(failed.session);
  } finally {
    dispose?.();
  }
});
