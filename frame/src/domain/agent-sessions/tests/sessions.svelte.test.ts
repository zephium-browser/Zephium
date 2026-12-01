import { expect, test, vi } from "vitest";
import { agentItem, agentNeed, agentScope, agentSession } from "$shared/testing/agent-sessions";
import { agentIntent, agentSessions, openAgentTranscript, type AgentTransport } from "../index";
import type { AgentItemsPageV1, AgentStreamV1 } from "$shared/ipc/bindings";

function connect(overrides: Partial<AgentTransport> = {}) {
  let projection: Parameters<AgentTransport["subscribe"]>[1];
  const unsubscribe = vi.fn();
  const transport = {
    subscribe: (_scope, receive) => {
      projection = receive;
      receive.sessions({ space: agentScope.space, sessions: [agentSession] });
      return unsubscribe;
    },
    ...overrides,
  } satisfies Partial<AgentTransport>;
  return {
    dispose: agentSessions.install(transport as AgentTransport, () => agentScope),
    get projection() {
      return projection;
    },
    unsubscribe,
  };
}

test("keeps summaries, asks and attention scoped to the current profile generation", async () => {
  const answer = vi.fn().mockRejectedValue("busy");
  const { projection, dispose, unsubscribe } = connect({ answer });
  try {
    const update = { ...agentSession, title: "Newest title", updated_at: "2026-11-28T12:00:01Z" };
    projection.tiles({ tiles: [update, { ...update, session: "foreign" }] });
    projection.needs({ space: agentScope.space, items: [agentNeed] });
    expect(agentSessions.bySpace(agentScope.space)).toEqual([agentSession]);
    expect(agentSessions.byTask(agentSession.task)).toEqual([agentSession]);
    expect(agentSessions.tile("foreign")).toBeUndefined();
    expect(agentSessions.tile(agentSession.session)?.title).toBe(update.title);
    expect(agentSessions.needs(agentScope.space)).toEqual([agentNeed]);
    agentSessions.seen(agentSession.session);
    expect(agentSessions.lit(update)).toBe(false);
    expect(agentSessions.lit({ ...update, updated_at: "2026-11-28T12:00:02Z" })).toBe(true);

    const call = (session: string) =>
      agentIntent(
        (client) => client.answer(session, agentNeed.request, { kind: "option", native: "accept" }),
        session,
      );
    await expect(call("foreign")).resolves.toEqual({ kind: "refused", reason: "not_found" });
    expect(answer).not.toHaveBeenCalled();
    await expect(call(agentSession.session)).resolves.toEqual({ kind: "refused", reason: "busy" });
    expect(agentSessions.needs(agentScope.space)).toEqual([agentNeed]);

    agentSessions.setScope({ profile: "other", space: "other-space" });
    projection.needs({ space: agentScope.space, items: [agentNeed] });
    expect(agentSessions.bySpace(agentScope.space)).toEqual([]);
    expect(agentSessions.tile(agentSession.session)).toBeUndefined();
    expect(unsubscribe).toHaveBeenCalledOnce();
  } finally {
    dispose();
  }
});

test("older handoff replies and replies from a retired scope cannot replace the current draft", () => {
  const { dispose } = connect();
  try {
    const id = agentSession.session;
    const older = agentSessions.prepareHandoff(id);
    const newer = agentSessions.prepareHandoff(id);
    const draft = { kind: "text", text: "New draft" } as const;
    expect(newer(draft)).toBe(true);
    expect(older({ kind: "text", text: "Old draft" })).toBe(false);
    expect(agentSessions.handoff(id)).toEqual(draft);
    const stale = agentSessions.prepareHandoff(id);
    agentSessions.setScope(null);
    expect(stale(draft)).toBe(false);
    expect(agentSessions.handoff(id)).toBeUndefined();
  } finally {
    dispose();
  }
});

test("merges focus and history by full sequence and revision, and settles request cards", async () => {
  const oldItem = {
    ...agentItem(1, { kind: "agent", markdown: "snapshot" }),
    seq: "18446744073709551614",
    status: "running",
  } as const;
  let receive: (event: AgentStreamV1) => void = () => {};
  const focus = vi.fn<AgentTransport["focus"]>(async (session, handler) => {
    if (session) {
      receive = handler;
      const newer = { ...oldItem, rev: 2, body: { kind: "agent", markdown: "stream" } } as const;
      handler({ kind: "item", value: newer });
      handler({ kind: "delta", value: { item: oldItem.id, append: " append" } });
      return { items: [oldItem], cursor: oldItem.seq };
    }
    return { items: [], cursor: null };
  });
  const history: AgentItemsPageV1 = {
    items: [
      {
        ...agentItem(2, { kind: "notice", text: "earlier", level: "info" }),
        seq: "18446744073709551613",
      },
      {
        ...agentItem(3, { kind: "agent", markdown: "malformed cursor" }),
        seq: "18446744073709551616",
      },
    ],
    cursor: null,
  };
  const items = vi.fn<AgentTransport["items"]>().mockResolvedValue(history);
  const { dispose } = connect({ focus, items });
  const opened = openAgentTranscript(agentSession.session);
  try {
    const { transcript } = opened;
    await vi.waitFor(() => expect(transcript.loading).toBe(false));
    expect(transcript.items.get(oldItem.id)?.body).toEqual({
      kind: "agent",
      markdown: "stream append",
    });
    await opened.older();
    expect(items).toHaveBeenCalledExactlyOnceWith(agentSession.session, oldItem.seq, 100);
    expect(transcript.ids).toEqual(["item-2", oldItem.id]);
    expect(transcript.hasEarlierHistory).toBe(true);
    receive({
      kind: "item",
      value: {
        ...oldItem,
        rev: 3,
        status: "done",
        body: { kind: "agent", markdown: "full final" },
      },
    });
    receive({ kind: "delta", value: { item: oldItem.id, append: " ignored" } });
    expect(transcript.items.get(oldItem.id)?.body).toEqual({
      kind: "agent",
      markdown: "full final",
    });
    const request = {
      id: agentNeed.request,
      item: null,
      kind: agentNeed.kind,
      options: agentNeed.options,
    };
    receive({ kind: "request", value: request });
    expect(transcript.requests.get(request.id)).toEqual(request);
    receive({ kind: "settled", value: { request: request.id } });
    receive({ kind: "request", value: request });
    expect(transcript.settled.has(request.id)).toBe(true);
    expect(transcript.requests.size).toBe(0);
    opened.close();
    await vi.waitFor(() => expect(focus).toHaveBeenLastCalledWith(null, expect.any(Function)));
    receive({ kind: "item", value: agentItem(100, { kind: "agent", markdown: "late" }) });
    expect(transcript.items.has("item-100")).toBe(false);
  } finally {
    opened.close();
    dispose();
  }
});

test("only admitted sequence numbers count as evidence of earlier history", async () => {
  const first = agentItem(1, { kind: "agent", markdown: "First reply" });
  const focus = vi.fn<AgentTransport["focus"]>(async (session) => ({
    items: session ? [first, { ...first, id: "invalid", seq: "001" }] : [],
    cursor: null,
  }));
  const { dispose } = connect({ focus });
  const opened = openAgentTranscript(agentSession.session);
  try {
    expect(opened.transcript.hasEarlierHistory).toBe(false);
    await vi.waitFor(() => expect(opened.transcript.loading).toBe(false));
    expect(opened.transcript.ids).toEqual([first.id]);
    expect(opened.transcript.hasEarlierHistory).toBe(false);
  } finally {
    opened.close();
    dispose();
  }
});
