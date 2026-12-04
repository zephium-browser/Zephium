import { afterEach, expect, test, vi } from "vitest";
import {
  agentNeed,
  agentScope,
  agentSession,
  claudeProvider,
  reviewerSession,
} from "$shared/testing/agent-sessions";
import {
  agentSessions,
  answerCodingNeed,
  codingNeeds,
  codingSessionRows,
  openCodingSession,
  type AgentTransport,
} from "../index";
import type { AgentSessionV1 } from "$shared/ipc/bindings";

let dispose: (() => void) | undefined;
afterEach(() => {
  dispose?.();
  dispose = undefined;
});

function connect(answer = vi.fn().mockResolvedValue(null)) {
  const builder = { ...agentSession, home_desk: "desk-one", started_at: "2026-11-28T10:00:00Z" };
  const reviewer = {
    ...reviewerSession,
    home_desk: "desk-one",
    started_at: "2026-11-28T11:00:00Z",
    state: { kind: "working", value: { turn: "turn-one" } },
  } satisfies AgentSessionV1;
  const elsewhere = { ...agentSession, session: "session-three", home_desk: "desk-two" };
  const transport = {
    subscribe: (_scope, receive) => {
      receive.sessions({ space: agentScope.space, sessions: [builder, reviewer, elsewhere] });
      receive.needs({ space: agentScope.space, items: [agentNeed] });
      return () => {};
    },
    answer,
  } satisfies Partial<AgentTransport>;
  dispose = agentSessions.install(transport as unknown as AgentTransport, () => agentScope);
  return answer;
}

test("lists a desk's coding sessions newest first, with a waiting ask winning the state", () => {
  connect();
  expect(codingSessionRows("desk-one")).toEqual([
    {
      session: reviewerSession.session,
      title: reviewerSession.title,
      agent: claudeProvider.provider.label,
      mark: "anthropic",
      state: "working",
      words: "Working",
    },
    {
      session: agentSession.session,
      title: agentSession.title,
      agent: "Codex",
      mark: "open_ai",
      state: "needs_you",
      words: "Needs you",
    },
  ]);
  expect(codingSessionRows("desk-two").map((row) => row.session)).toEqual(["session-three"]);
  expect(codingSessionRows("unknown")).toEqual([]);
});

test("needs carry the agent's own choices and answer only with one of them", async () => {
  const answer = connect();
  expect(codingNeeds()).toEqual([
    {
      session: agentSession.session,
      request: agentNeed.request,
      agent: "Codex",
      mark: "open_ai",
      title: agentSession.title,
      summary: agentNeed.summary,
      detail: "pnpm test parser",
      options: [
        { id: "cancel", label: "Cancel", primary: false },
        { id: "acceptWithExecpolicyAmendment", label: "Always allow this command", primary: false },
        { id: "accept", label: "Allow once", primary: true },
      ],
      createdAt: agentNeed.created_at,
    },
  ]);
  await expect(answerCodingNeed(agentSession.session, agentNeed.request, "invented")).resolves.toBe(
    false,
  );
  await expect(answerCodingNeed(agentSession.session, "other-request", "accept")).resolves.toBe(
    false,
  );
  await expect(answerCodingNeed("session-three", agentNeed.request, "accept")).resolves.toBe(false);
  expect(answer).not.toHaveBeenCalled();
  await expect(answerCodingNeed(agentSession.session, agentNeed.request, "accept")).resolves.toBe(
    true,
  );
  expect(answer).toHaveBeenCalledWith(agentSession.session, agentNeed.request, {
    kind: "option",
    native: "accept",
  });
});

test("opening asks the shell to reveal only a session of the current space", () => {
  const reveal = vi.fn();
  const target = new EventTarget();
  vi.stubGlobal("window", target);
  target.addEventListener("zephium:control-reveal", reveal);
  try {
    expect(openCodingSession(agentSession.session)).toBe(false);
    connect();
    expect(openCodingSession("missing")).toBe(false);
    expect(openCodingSession(agentSession.session)).toBe(true);
    expect(reveal).toHaveBeenCalledOnce();
    expect((reveal.mock.calls[0]![0] as CustomEvent).detail).toEqual({
      ...agentScope,
      session: agentSession.session,
    });
  } finally {
    vi.unstubAllGlobals();
  }
});

test("with no space connected nothing is listed or waiting", () => {
  expect(codingSessionRows("desk-one")).toEqual([]);
  expect(codingNeeds()).toEqual([]);
});
