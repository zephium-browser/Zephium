import { expect, test, vi } from "vitest";
import type { ResourceSummary } from "$shared/ipc/bindings";

const host = vi.hoisted(() => ({
  call: vi.fn(),
  changed: null as null | ((event: { payload: unknown }) => void),
}));
vi.mock("$shared/ipc/bindings", async () => {
  const { mockBindings } = await import("$shared/testing/bindings");
  return mockBindings({ resourceCall: host.call });
});
vi.mock("$shared/ipc/native-events", () => ({
  events: {
    resourceChanged: {
      listen: async (listener: typeof host.changed) => {
        host.changed = listener;
        return () => {};
      },
    },
  },
}));

const profile = "00000000000000000000000001";

function row(id: string): ResourceSummary {
  return {
    id,
    revision: "1",
    title: "Kept",
    pinned: false,
    updated_at: "1",
    completed: false,
    due_date: null,
    due_time: null,
    status: "open",
    assignee: "user",
    origin: "user",
    context: null,
    sort_key: null,
    work: null,
  };
}

function serve() {
  host.call.mockImplementation(async () => ({
    profile,
    response: {
      kind: "task_page",
      metadata: [],
      lists: [],
      items: [row("00000000000000000000000009")],
      next: null,
      counts: { inbox: 0, today: 0, overdue: 0, upcoming: 0, all: 1, completed: 0, trash: 0 },
    },
  }));
}

const settled = () => new Promise((resolve) => setTimeout(resolve, 20));

/** A component cleanup cannot await, so stopping must not leave work that
 *  lands after the next start and tears down what it just built. */
test("a session restarted straight after being stopped still loads", async () => {
  const { taskSession } = await import("../tasks.svelte");
  serve();
  const session = taskSession(profile, "restart");
  await session.start();
  expect(session.items.length).toBe(1);

  // Exactly what a remount does: fire-and-forget cleanup, immediate restart.
  session.stop();
  await session.start();
  await settled();

  expect(session.items.length).toBe(1);
  expect(session.error).toBeNull();
});

test("a stopped session keeps its rows to draw while they are read again", async () => {
  const { taskSession } = await import("../tasks.svelte");
  serve();
  const session = taskSession(profile, "released");
  await session.start();
  expect(session.items.length).toBe(1);

  session.stop();
  await settled();
  expect(session.items.length).toBe(1);
  expect(session.error).toBeNull();
  let answer!: () => void;
  const answered = new Promise<void>((resolve) => (answer = resolve));
  const forward = host.call.getMockImplementation()!;
  host.call.mockImplementation(async (owner, call) => {
    await answered;
    return forward(owner, call);
  });
  const restarted = session.start();
  await settled();
  // Shown again, the host has rows while the listing is read, not "Loading…".
  expect(session.loading).toBe(true);
  expect(session.rows.length).toBe(1);
  answer();
  await restarted;
  session.stop();
});

test("the least recently used clean session is let go, never one with unsaved work", async () => {
  const { taskSession } = await import("../tasks.svelte");
  serve();
  const keep = taskSession(profile, "lru-unsaved");
  keep.captureDraft = "half a thought";
  const first = taskSession(profile, "lru-0");
  const others = Array.from({ length: 8 }, (_, index) => taskSession(profile, `lru-${index + 1}`));
  expect(taskSession(profile, "lru-unsaved")).toBe(keep);
  expect(taskSession(profile, "lru-0")).not.toBe(first);
  expect(taskSession(profile, `lru-8`)).toBe(others.at(-1));
  keep.captureDraft = "";
});

async function editingSession(name: string) {
  const { resourceTestServer } = await import("$shared/testing/resources/server");
  const { TaskSession } = await import("../tasks.svelte");
  const server = resourceTestServer(profile);
  host.call.mockImplementation(server.call);
  const session = new TaskSession(profile);
  await session.start();
  const id = (await session.create({ title: name }))!;
  return { server, session, id };
}

test("renaming a list deleted elsewhere cannot create a replacement", async () => {
  const { session } = await editingSession("Read notes");
  const list = (await session.saveList("Research"))!;
  expect(await session.deleteList(list.id)).toBe(true);
  host.call.mockClear();
  expect(await session.saveList("Books", list.id)).toBeNull();
  expect(session.failure).toBe("not_found");
  expect(host.call.mock.calls.some(([, call]) => call.kind === "mutate")).toBe(false);
  expect(session.lists).toHaveLength(0);
  session.stop();
});

test("a new list cannot retry an earlier deletion in place of its own save", async () => {
  const { session, server } = await editingSession("Read notes");
  const list = (await session.saveList("Archived"))!;
  const requests: string[] = [];
  host.call.mockImplementation(async (owner, call) => {
    if (call.kind === "mutate" && call.command.intent.kind === "delete_task_list") {
      requests.push(call.command.request_id);
      if (requests.length === 1)
        return { profile, response: { kind: "error", error: "unavailable" } };
    }
    return server.call(owner, call);
  });
  expect(await session.deleteList(list.id)).toBe(false);
  expect(await session.saveList("Books")).toBeNull();
  expect(requests).toHaveLength(1);
  expect(session.lists[0]?.id).toBe(list.id);
  await session.retry();
  expect(requests).toEqual([requests[0], requests[0]]);
  expect(session.lists).toHaveLength(0);
  expect((await session.saveList("Books"))?.title).toBe("Books");
  session.stop();
});

test.each([true, false])(
  "a conflict retry respects discard during reload (discard: %s)",
  async (discard) => {
    const { session, server } = await editingSession("Read notes");
    const list = (await session.saveList("Research"))!;
    server.lists.set(list.id, { ...list, revision: "2", title: "From another window" });
    expect(await session.saveList("Reading", list.id)).toBeNull();
    expect(session.failure).toBe("conflict");
    let release!: () => void;
    const held = new Promise<void>((resolve) => (release = resolve));
    host.call.mockImplementation(async (owner, call) => {
      if (call.kind === "list_tasks") await held;
      return server.call(owner, call);
    });
    const retrying = session.retry();
    const discarding = discard ? session.discard() : null;
    release();
    await Promise.all([retrying, discarding]);
    expect(session.failure).toBeNull();
    expect(session.lists[0]?.title).toBe(discard ? "From another window" : "Reading");
    expect(await session.flush()).toBe(true);
    session.stop();
  },
);

test("a discarded list receipt cannot settle a different save", async () => {
  const { session, server } = await editingSession("Read notes");
  let release!: () => void;
  const held = new Promise<void>((resolve) => (release = resolve));
  const names: string[] = [];
  host.call.mockImplementation(async (owner, call) => {
    if (call.kind === "mutate" && call.command.intent.kind === "create_task_list") {
      names.push(call.command.intent.title);
      if (names.length === 1) await held;
    }
    return server.call(owner, call);
  });
  const first = session.saveList("One");
  await session.discard();
  const next = session.saveList("Two");
  release();
  expect(await first).toBeNull();
  expect((await next)?.title).toBe("Two");
  expect(names).toEqual(["One", "Two"]);
  expect(await session.flush()).toBe(true);
  session.stop();
});

test("a page started before a list save cannot put the old name back", async () => {
  const { session, server } = await editingSession("Read notes");
  const list = (await session.saveList("Research"))!;
  let release!: () => void;
  const held = new Promise<void>((resolve) => (release = resolve));
  let captured!: () => void;
  const ready = new Promise<void>((resolve) => (captured = resolve));
  host.call.mockImplementation(async (owner, call) => {
    const reply = await server.call(owner, call);
    if (call.kind === "list_tasks") {
      captured();
      await held;
    }
    return reply;
  });
  const before = session.reload();
  await ready;
  await session.saveList("Reading", list.id);
  release();
  await before;
  expect(session.lists).toMatchObject([{ id: list.id, title: "Reading" }]);
  session.stop();
});

test.each(["list_tasks", "task_overview"] as const)(
  "%s refreshes counts when a rename overtakes it",
  async (source) => {
    vi.useFakeTimers();
    const { session, server, id } = await editingSession("Read notes");
    let finish!: () => void;
    let release!: () => void;
    const write = new Promise<void>((resolve) => (finish = resolve));
    const read = new Promise<void>((resolve) => (release = resolve));
    try {
      await vi.advanceTimersByTimeAsync(150);
      const list = (await session.saveList("Research"))!;
      const calls: string[] = [];
      host.call.mockImplementation(async (owner, call) => {
        const reply = await server.call(owner, call);
        calls.push(call.kind);
        if (reply.response.kind === "task_list_applied") await write;
        if (call.kind === source) await read;
        return reply;
      });
      const saving = session.saveList("Reading", list.id);
      await vi.advanceTimersByTimeAsync(0);
      // The rename was applied with zero members. A task moved before the next read.
      const content = server.records.get(id)!.draft.content;
      if (content.kind !== "task") throw new Error("expected a task");
      content.details.list = list.id;
      const listing = source === "list_tasks" ? session.reload() : null;
      if (!listing)
        host.changed?.({ payload: { profile, kind: "task_list", id: list.id, revision: "2" } });
      await vi.advanceTimersByTimeAsync(150);
      expect(calls).toContain(source);
      finish();
      await saving;
      release();
      await listing;
      await vi.advanceTimersByTimeAsync(250);
      expect(session.lists).toMatchObject([{ title: "Reading", count: 1 }]);
      expect(calls.filter((kind) => kind === "mutate")).toHaveLength(1);
    } finally {
      finish();
      release();
      session.stop();
      vi.useRealTimers();
    }
  },
);

test.each(["list_tasks", "task_overview"] as const)(
  "a late %s result cannot undo a newer list read",
  async (source) => {
    vi.useFakeTimers();
    const { session, server } = await editingSession("Read notes");
    let release!: () => void;
    const held = new Promise<void>((resolve) => (release = resolve));
    try {
      await vi.advanceTimersByTimeAsync(150);
      const list = (await session.saveList("Research"))!;
      const notify = () =>
        host.changed?.({ payload: { profile, kind: "task_list", id: list.id, revision: "2" } });
      host.call.mockImplementation(async (owner, call) => {
        const reply = await server.call(owner, call);
        if (call.kind === source) await held;
        return reply;
      });
      const first = source === "list_tasks" ? session.reload() : notify();
      await vi.advanceTimersByTimeAsync(150);
      server.lists.set(list.id, { ...list, title: "Reading", revision: "2" });
      if (source === "list_tasks") notify();
      else await session.reload();
      await vi.advanceTimersByTimeAsync(150);
      expect(session.lists[0]?.title).toBe("Reading");
      release();
      await first;
      await vi.advanceTimersByTimeAsync(0);
      expect(session.lists[0]?.title).toBe("Reading");
    } finally {
      release();
      session.stop();
      vi.useRealTimers();
    }
  },
);

test("a delayed rename cannot replace a newer count at the same list revision", async () => {
  const { session, server } = await editingSession("Read notes");
  const list = (await session.saveList("Research"))!;
  host.call.mockImplementation(async (owner, call) => {
    const reply = await server.call(owner, call);
    if (reply.response.kind === "task_list_applied") {
      await session.create({ title: "Read later", list: list.id });
      await session.reload();
    }
    return reply;
  });
  const result = await session.saveList("Reading", list.id);
  expect(result).toMatchObject({ title: "Reading", count: 1 });
  expect(session.lists).toMatchObject([{ title: "Reading", count: 1 }]);
  session.stop();
});

test.each(["rename replay", "another window"])(
  "refresh membership when a list is deleted (%s)",
  async (source) => {
    vi.useFakeTimers();
    const { session, server } = await editingSession("Read notes");
    try {
      const list = (await session.saveList("Research"))!;
      const member = (await session.create({ title: "Inside", list: list.id }))!;
      await vi.advanceTimersByTimeAsync(150);
      let lost = true;
      host.call.mockImplementation(async (owner, call) => {
        const reply = await server.call(owner, call);
        if (reply.response.kind === "task_list_applied") {
          if (lost) {
            lost = false;
            return { profile, response: { kind: "error", error: "unavailable" } };
          }
          reply.response.list = server.lists.get(list.id)!;
        }
        return reply;
      });
      if (source === "rename replay") expect(await session.saveList("Reading", list.id)).toBeNull();
      const revision = server.lists.get(list.id)!.revision;
      await server.call(profile, {
        kind: "mutate",
        command: {
          version: 1,
          request_id: "remove-list",
          intent: { kind: "delete_task_list", id: list.id, expected_revision: revision },
        },
      });
      host.changed?.({
        payload: {
          profile,
          kind: "task_list",
          id: list.id,
          revision: String(Number(revision) + 1),
        },
      });
      await vi.advanceTimersByTimeAsync(150);
      expect(session.lists).toHaveLength(0);
      if (source === "rename replay") expect(await session.saveList("Reading", list.id)).toBeNull();
      await vi.advanceTimersByTimeAsync(250);
      expect(session.rows.find((row) => row.id === member)).toMatchObject({
        inbox: true,
        list: null,
      });
      expect(await session.flush()).toBe(true);
    } finally {
      session.stop();
      vi.useRealTimers();
    }
  },
);

test.each(["fast", "pending", "refused", "stopped"])(
  "loading another page cannot cancel the refresh for a deleted list (%s)",
  async (step) => {
    vi.useFakeTimers();
    const { session, server, id } = await editingSession("Read notes");
    let release!: () => void;
    const wait = new Promise<void>((done) => (release = done));
    try {
      const list = (await session.saveList("Research"))!;
      const member = (await session.create({ title: "Inside", list: list.id }))!;
      const fixture = server.records.get(id)!;
      for (let n = 100; n < 200; n++) {
        const key = String(n).padStart(26, "0");
        server.records.set(key, { ...fixture, id: key });
      }
      await session.reload(false, true);
      expect(session.next).not.toBeNull();
      expect(session.rows.find((row) => row.id === member)?.list).toBe(list.id);
      expect(await session.deleteList(list.id)).toBe(true);
      let firstPages = 0;
      let more = 0;
      host.call.mockImplementation(async (owner, call) => {
        if (call.kind === "list_tasks") {
          if (!call.query.after) firstPages++;
          else if (++more === 1 && step !== "fast") {
            await wait;
            if (step === "refused")
              return { profile, response: { kind: "error", error: "unavailable" } };
          }
        }
        return server.call(owner, call);
      });
      const listing = session.reload(true);
      if (step !== "fast") {
        await vi.advanceTimersByTimeAsync(200);
        expect(more).toBe(1);
        expect(firstPages).toBe(0);
        if (step === "stopped") session.stop();
      }
      release();
      await listing;
      if (step === "refused") expect(session.error).toBe("unavailable");
      await vi.advanceTimersByTimeAsync(250);
      if (step === "stopped") {
        expect(firstPages).toBe(0);
        return;
      }
      expect(firstPages).toBe(1);
      expect(session.rows).toHaveLength(step === "refused" ? 100 : 102);
      expect(!!session.next).toBe(step === "refused");
      expect(session.rows.find((row) => row.id === member)).toMatchObject({
        list: null,
        inbox: true,
      });
    } finally {
      release();
      session.stop();
      vi.useRealTimers();
    }
  },
);

test("a replay can report a list removed after the original rename", async () => {
  const { session, server } = await editingSession("Read notes");
  const list = (await session.saveList("Research"))!;
  let lost = true;
  host.call.mockImplementation(async (owner, call) => {
    const reply = await server.call(owner, call);
    if (reply.response.kind === "task_list_applied") {
      if (lost) {
        lost = false;
        return { profile, response: { kind: "error", error: "unavailable" } };
      }
      // On replay the store reads the current list, including any later deletion.
      reply.response.list = { ...reply.response.list, revision: "3", deleted: true };
    }
    return reply;
  });
  expect(await session.saveList("Reading", list.id)).toBeNull();
  expect(await session.saveList("Reading", list.id)).toBeNull();
  expect(session.lists).toHaveLength(0);
  expect(await session.flush()).toBe(true);
  session.stop();
});

test.each([true, false])(
  "a later list change wins over a delayed rename receipt (deleted: %s)",
  async (deleted) => {
    const { session, server } = await editingSession("Read notes");
    const list = (await session.saveList("Research"))!;
    host.call.mockImplementation(async (owner, call) => {
      const result = await server.call(owner, call);
      if (result.response.kind === "task_list_applied") {
        server.lists.set(list.id, { ...list, revision: "3", title: "Current", deleted });
        await session.reload();
      }
      return result;
    });
    const result = await session.saveList("Previous", list.id);
    expect(result?.title).toBe(deleted ? undefined : "Current");
    expect(session.lists.map((row) => row.title)).toEqual(deleted ? [] : ["Current"]);
    expect(await session.flush()).toBe(true);
    session.stop();
  },
);

test.each(["different list", "missing", "no revision", "unchanged revision"] as const)(
  "a malformed rename receipt is not a confirmation (%s)",
  async (fault) => {
    const { session, server } = await editingSession("Read notes");
    const list = (await session.saveList("Research"))!;
    host.call.mockImplementation(async (owner, call) => {
      const result = await server.call(owner, call);
      const reply = result.response;
      if (reply.kind === "task_list_applied") {
        if (fault === "different list") reply.list.id = "other";
        else if (fault === "no revision") reply.list.revision = "";
        else if (fault === "unchanged revision") reply.list.revision = list.revision;
        else Reflect.deleteProperty(reply, "list");
      }
      return result;
    });
    expect(await session.saveList("Reading", list.id)).toBeNull();
    expect(session.failure).toBe("outcome_unknown");
    expect(session.lists).toMatchObject([{ id: list.id, title: "Research" }]);
    session.stop();
  },
);

test("undoing a date change consumes history instead of recording its inverse", async () => {
  const { session, id } = await editingSession("Schedule");
  await session.schedule(id, "2026-09-25");
  await session.undo();
  expect(session.rows.find((row) => row.id === id)?.dueDate).toBeNull();
  // The next undo reverses creation, not the undo of scheduling.
  await session.undo();
  expect(session.rows).toHaveLength(0);
  expect(session.undoable).toBe(false);
  session.stop();
});

test("a lost create reply is replayed as the same request without being asked", async () => {
  const { resourceTestServer } = await import("$shared/testing/resources/server");
  const { TaskSession } = await import("../tasks.svelte");
  const server = resourceTestServer(profile);
  const requests: string[] = [];
  host.call.mockImplementation(async (owner, call) => {
    const result = await server.call(owner, call);
    if (call.kind !== "mutate") return result;
    requests.push(call.command.request_id);
    return requests.length === 1
      ? { profile, response: { kind: "error", error: "outcome_unknown" } }
      : result;
  });
  const session = new TaskSession(profile);
  await session.start();
  vi.useFakeTimers();
  const created = session.create({ title: "Keep this thought" });
  await vi.advanceTimersByTimeAsync(1000);
  vi.useRealTimers();
  expect(await created).toBeTruthy();
  expect(server.records.size).toBe(1);
  expect(new Set(requests).size).toBe(1);
  expect(session.failure).toBeNull();
  session.stop();
});

/** Retry must leave a write that is already on its way alone: that write still
 *  owns its request, and clearing it left its own reply reading nothing. */
test("retrying a failed edit leaves a write that is already on its way alone", async () => {
  const { server, session, id } = await editingSession("Held");
  const other = (await session.create({ title: "Broken" }))!;
  let release!: () => void;
  const held = new Promise<void>((resolve) => (release = resolve));
  let sent!: () => void;
  const writeSent = new Promise<void>((resolve) => (sent = resolve));
  let broken = true;
  host.call.mockImplementation(async (owner, call) => {
    if (call.kind === "mutate" && call.command.intent.kind === "update_task") {
      if (call.command.intent.id === id) {
        sent();
        await held;
      } else if (broken) {
        broken = false;
        return { profile, response: { kind: "error", error: "unavailable" } };
      }
    }
    return server.call(owner, call);
  });
  const saving = session.setStatus(id, "done");
  await writeSent;
  expect(await session.setStatus(other, "done")).toBe(false);
  expect(session.failure).toBe("unavailable");
  const retried = session.retry();
  release();
  await Promise.all([saving, retried]);
  expect(await session.flush()).toBe(true);
  const status = (task: string) => {
    const content = server.records.get(task)?.draft.content;
    return content?.kind === "task" ? content.status : null;
  };
  expect(status(id)).toBe("done");
  expect(status(other)).toBe("done");
  expect(session.failure).toBeNull();
  session.stop();
});

test("a write native never answers is kept, and retried as one request", async () => {
  const { resourceTestServer } = await import("$shared/testing/resources/server");
  const { TaskSession } = await import("../tasks.svelte");
  const server = resourceTestServer(profile);
  let answering = false;
  host.call.mockImplementation(async (owner, call) => {
    const result = await server.call(owner, call);
    return call.kind === "mutate" && !answering
      ? { profile, response: { kind: "error", error: "outcome_unknown" } }
      : result;
  });
  const session = new TaskSession(profile);
  await session.start();
  session.captureDraft = "Keep this thought";
  vi.useFakeTimers();
  const created = session.create({ title: session.captureDraft });
  await vi.advanceTimersByTimeAsync(10_000);
  vi.useRealTimers();
  expect(await created).toBeNull();
  expect(session.captureDraft).toBe("Keep this thought");
  expect(session.failure).toBe("outcome_unknown");
  expect(await session.flush()).toBe(false);
  answering = true;
  await session.retry();
  expect(server.records.size).toBe(1);
  expect(session.captureDraft).toBe("");
  expect(session.failure).toBeNull();
  session.stop();
});

test("a later refusal cannot change the result of an applied task edit", async () => {
  const { server, session, id } = await editingSession("Two edits");
  let writes = 0;
  host.call.mockImplementation(async (owner, call) => {
    if (call.kind === "mutate" && ++writes === 2)
      return { profile, response: { kind: "error", error: "unavailable" } };
    return server.call(owner, call);
  });
  const first = session.setStatus(id, "done");
  const second = session.setPinned(id, true);
  expect(await Promise.all([first, second])).toEqual([true, false]);
  expect(session.failure).toBe("unavailable");
  expect(server.records.get(id)?.draft).toMatchObject({
    pinned: false,
    content: { status: "done" },
  });
  await session.retry();
  expect(writes).toBe(3);
  expect(server.records.get(id)?.draft.pinned).toBe(true);
  session.stop();
});

test.each([true, false])(
  "a discarded task write gets its own reply (applied=%s)",
  async (applied) => {
    const { server, session, id } = await editingSession("Before discard");
    const requests: string[] = [];
    const acknowledged: string[] = [];
    let release!: () => void;
    let sent!: () => void;
    const waiting = new Promise<void>((done) => (sent = done));
    const held = new Promise<void>((done) => (release = done));
    host.call.mockImplementation(async (owner, call) => {
      if (call.kind === "acknowledge") acknowledged.push(call.request_id);
      if (call.kind === "mutate") {
        requests.push(call.command.request_id);
        if (requests.length === 1) {
          sent();
          await held;
          if (!applied) return { profile, response: { kind: "error", error: "conflict" } };
        }
      }
      return server.call(owner, call);
    });
    const discarded = session.setPinned(id, true);
    await waiting;
    await session.discard();
    const next = session.setStatus(id, "active");
    release();
    const results = await Promise.all([discarded, next]);
    expect(await session.flush()).toBe(true);
    expect(acknowledged).toEqual(applied ? requests : requests.slice(1));
    expect(results).toEqual([false, true]);
    expect(requests).toHaveLength(2);
    expect(session.failure).toBeNull();
    expect(session.rows[0]).toMatchObject({ pinned: applied, status: "active", pending: false });
    session.stop();
  },
);

test("a confirmed write outliving Discard is read back without an undo entry", async ({
  onTestFinished,
}) => {
  const { server, session, id } = await editingSession("Reconcile");
  let sent!: () => void;
  let release!: () => void;
  const waiting = new Promise<void>((done) => (sent = done));
  const held = new Promise<void>((done) => (release = done));
  host.call.mockImplementation(async (owner, call) => {
    if (call.kind === "mutate") {
      sent();
      await held;
    }
    return server.call(owner, call);
  });
  vi.useFakeTimers();
  onTestFinished(() => {
    vi.useRealTimers();
  });
  const saving = session.setStatus(id, "done");
  await waiting;
  await session.discard();
  expect(session.rows[0]?.status).toBe("open");
  release();
  expect(await saving).toBe(false);
  await vi.advanceTimersByTimeAsync(500);
  expect(session.rows[0]?.status).toBe("done");
  expect(session.notice).toBeNull();
  // Undo still belongs to creation.
  await session.undo();
  expect(session.rows).toHaveLength(0);
  session.stop();
});

test("trash refuses the revision of a different task before issuing a write", async () => {
  const { server, session, id } = await editingSession("First");
  const other = (await session.create({ title: "Second" }))!;
  const writes: string[] = [];
  host.call.mockImplementation(async (owner, call) => {
    if (call.kind === "mutate") writes.push(call.command.request_id);
    return server.call(owner, call.kind === "get" ? { ...call, id: other } : call);
  });
  expect(await session.setTrashed(id, true)).toBe(false);
  expect(writes).toEqual([]);
  expect(server.records.get(id)?.trashed).toBe(false);
  expect(session.failure).toBe("unavailable");
  await session.discard();
  session.stop();
});

test.each(["request", "task", "kind", "missing"] as const)(
  "a mismatched %s in a task reply keeps the original request for retry",
  async (mismatch) => {
    const { server, session, id } = await editingSession("Keep this task");
    const requests: string[] = [];
    const acknowledged: string[] = [];
    host.call.mockImplementation(async (owner, call) => {
      const reply = await server.call(owner, call);
      if (call.kind === "acknowledge") acknowledged.push(call.request_id);
      if (call.kind !== "mutate" || reply.response.kind !== "applied") return reply;
      requests.push(call.command.request_id);
      if (requests.length > 1) return reply;
      const { record } = reply.response;
      const wrong = {
        request: { request_id: "another-request" },
        task: { record: { ...record, id: "00000000000000000000000099" } },
        kind: { record: { ...record, draft: { ...record.draft, content: { kind: "note" } } } },
        missing: { record: null },
      }[mismatch];
      return { profile, response: { ...reply.response, ...wrong } };
    });
    expect(await session.setPinned(id, true)).toBe(false);
    expect(session.failure).toBe("outcome_unknown");
    expect(acknowledged).toEqual([]);
    expect(session.rows.map((row) => row.id)).toEqual([id]);
    await session.retry();
    expect(requests).toEqual([requests[0], requests[0]]);
    expect(acknowledged).toEqual([requests[0]]);
    expect(session.failure).toBeNull();
    expect(session.rows[0]).toMatchObject({ pinned: true, pending: false });
    session.stop();
  },
);

test("a busy native takes the same edit a moment later", async () => {
  const { server, session, id } = await editingSession("Busy");
  let busy = true;
  host.call.mockImplementation(async (owner, call) => {
    if (call.kind === "mutate" && busy) {
      busy = false;
      return { profile, response: { kind: "error", error: "capacity" } };
    }
    return server.call(owner, call);
  });
  session.rename(id, "Busy day");
  vi.useFakeTimers();
  const saved = session.flush();
  await vi.advanceTimersByTimeAsync(1000);
  vi.useRealTimers();
  expect(await saved).toBe(true);
  expect(server.records.get(id)?.draft.title).toBe("Busy day");
  expect(session.failure).toBeNull();
  session.stop();
});

test("typing into a task asks for no new totals", async () => {
  const { server, session, id } = await editingSession("Totals");
  // Creating it moved the totals; that refresh is not this test's.
  await new Promise((resolve) => setTimeout(resolve, 150));
  const calls: string[] = [];
  host.call.mockImplementation(async (owner, call) => {
    calls.push(call.kind);
    return server.call(owner, call);
  });
  session.rename(id, "Totals stay");
  await session.flush();
  await session.setPinned(id, true);
  await new Promise((resolve) => setTimeout(resolve, 150));
  expect(calls).toContain("mutate");
  expect(calls).not.toContain("task_overview");
  session.stop();
});

/** A discard drops queued work while a write is unanswered. Its reply must
 *  then leave the queue alone, or it takes the next edit with it. */
test("an edit queued while a discarded write is unanswered is still saved", async () => {
  const { server, session, id } = await editingSession("Original");
  let release!: () => void;
  const unanswered = new Promise<void>((resolve) => (release = resolve));
  host.call.mockImplementation(async (owner, call) => {
    if (call.kind === "mutate" && call.command.intent.kind === "update_task") await unanswered;
    return server.call(owner, call);
  });
  session.rename(id, "Discarded");
  const write = session.flush();
  await settled();
  const discarded = session.discard();
  const second = session.setStatus(id, "done");
  release();
  await Promise.allSettled([write, discarded, second]);
  expect(await second).toBe(true);
  expect(await session.flush()).toBe(true);
  const content = server.records.get(id)!.draft.content;
  expect(content.kind === "task" && content.status).toBe("done");
  session.stop();
});

test("an earlier title save cannot replace newer typing", async () => {
  const { server, session, id } = await editingSession("Original");
  let release!: () => void;
  const gate = new Promise<void>((resolve) => (release = resolve));
  host.call.mockImplementation(async (owner, call) => {
    if (call.kind === "mutate" && call.command.intent.kind === "update_task") await gate;
    return server.call(owner, call);
  });
  session.rename(id, "First edit");
  const first = session.flush();
  await settled();
  session.rename(id, "Second edit");
  release();
  await first;
  expect(session.rows.find((row) => row.id === id)?.title).toBe("Second edit");
  await session.flush();
  expect(server.records.get(id)?.draft.title).toBe("Second edit");
  session.stop();
});

test("failed edits remain visible across reload and host teardown", async () => {
  const { server, session, id } = await editingSession("Original");
  host.call.mockImplementation(async (owner, call) =>
    call.kind === "mutate"
      ? { profile, response: { kind: "error", error: "unavailable" } }
      : server.call(owner, call),
  );
  session.rename(id, "Retained edit");
  expect(await session.flush()).toBe(false);
  await session.reload();
  expect(session.rows.find((row) => row.id === id)?.title).toBe("Retained edit");
  expect(session.failure).toBe("unavailable");
  session.stop();
  await settled();
  await session.start();
  expect(session.rows.find((row) => row.id === id)?.title).toBe("Retained edit");
  host.call.mockImplementation(server.call);
  await session.retry();
  expect(server.records.get(id)?.draft.title).toBe("Retained edit");
  expect(session.failure).toBeNull();
  session.stop();
});

/** A listing and a write can overlap: the page was read before the write
 *  settled, so its row is older than what the session already holds. */
test("a slow listing cannot replace a write that settled after it was asked", async () => {
  const { server, session, id } = await editingSession("Original");
  let release!: () => void;
  const held = new Promise<void>((resolve) => (release = resolve));
  let listed!: () => void;
  const asked = new Promise<void>((resolve) => (listed = resolve));
  host.call.mockImplementation(async (owner, call) => {
    const reply = await server.call(owner, call);
    if (call.kind === "list_tasks") {
      listed();
      await held;
    }
    return reply;
  });
  const reloading = session.reload();
  await asked;
  session.rename(id, "Saved while listing");
  await session.prioritize(id, "high");
  expect(await session.flush()).toBe(true);
  release();
  await reloading;
  expect(session.rows.find((row) => row.id === id)?.priority).toBe("high");
  expect(session.rows.find((row) => row.id === id)?.title).toBe("Saved while listing");
  session.stop();
});

test("external description revisions refresh a selected task", async () => {
  const { server, session, id } = await editingSession("Shared task");
  await session.load(id);
  const record = structuredClone(server.records.get(id)!);
  record.revision = "2";
  if (record.draft.content.kind === "task") record.draft.content.description = "Edited elsewhere";
  server.records.set(id, record);
  await session.reload();
  await settled();
  expect(session.rows.find((row) => row.id === id)?.description).toBe("Edited elsewhere");
  session.stop();
});

test("same-field conflict preserves local text until explicit retry", async () => {
  const { server, session, id } = await editingSession("Original");
  session.rename(id, "My edit");
  const record = structuredClone(server.records.get(id)!);
  record.revision = "2";
  record.draft.title = "Their edit";
  server.records.set(id, record);
  expect(await session.flush()).toBe(false);
  expect(server.records.get(id)?.draft.title).toBe("Their edit");
  expect(session.rows.find((row) => row.id === id)?.title).toBe("My edit");
  expect(session.failure).toBe("conflict");
  await session.retry();
  expect(server.records.get(id)?.draft.title).toBe("My edit");
  session.stop();
});

test("an edit to one field leaves another actor's change to a different field alone", async () => {
  const { server, session, id } = await editingSession("Original");
  const record = structuredClone(server.records.get(id)!);
  record.revision = "2";
  if (record.draft.content.kind === "task") record.draft.content.details.priority = "high";
  server.records.set(id, record);
  session.rename(id, "Renamed here");
  expect(await session.flush()).toBe(true);
  const saved = server.records.get(id)!;
  expect(saved.draft.title).toBe("Renamed here");
  expect(saved.draft.content.kind === "task" && saved.draft.content.details.priority).toBe("high");
  expect(session.failure).toBeNull();
  session.stop();
});

test("a settled write refreshes totals without reloading the list", async () => {
  const { server, session, id } = await editingSession("Count me");
  await settled();
  const calls: string[] = [];
  host.call.mockImplementation(async (owner, call) => {
    calls.push(call.kind === "mutate" ? call.command.intent.kind : call.kind);
    return server.call(owner, call);
  });
  await session.setStatus(id, "done");
  // Totals follow on the refresh debounce.
  await new Promise((resolve) => setTimeout(resolve, 150));
  expect(calls).not.toContain("list_tasks");
  expect(calls).not.toContain("get");
  expect(calls).toContain("update_task");
  expect(calls).toContain("task_overview");
  expect(session.counts.completed).toBe(1);
  session.stop();
});

test("a deadline and an estimate are written and undone like any other field", async () => {
  const { server, session, id } = await editingSession("Estimate");
  await session.setDeadline(id, "2026-10-02");
  await session.setDuration(id, 90);
  const details = () => {
    const content = server.records.get(id)!.draft.content;
    return content.kind === "task" ? [content.details.deadline, content.details.duration] : [];
  };
  expect(details()).toEqual(["2026-10-02", 90]);
  expect(session.rows.find((row) => row.id === id)).toMatchObject({
    deadline: "2026-10-02",
    duration: 90,
  });
  await session.undo();
  await session.undo();
  expect(details()).toEqual([null, null]);
  session.stop();
});

function recordMutations() {
  const sent: string[] = [];
  const forward = host.call.getMockImplementation()!;
  host.call.mockImplementation(async (owner, call) => {
    if (call.kind === "mutate") sent.push(call.command.intent.kind);
    return forward(owner, call);
  });
  return sent;
}

test("a title cleared to retype it neither fails nor conflicts", async () => {
  const { server, session, id } = await editingSession("Call mom");
  const sent = recordMutations();
  vi.useFakeTimers();
  session.rename(id, "");
  await vi.advanceTimersByTimeAsync(2000);
  expect(sent).toEqual([]);
  expect(session.failure).toBeNull();
  session.rename(id, "Call dad");
  await vi.advanceTimersByTimeAsync(2000);
  vi.useRealTimers();
  expect(await session.flush()).toBe(true);
  expect(server.records.get(id)?.draft.title).toBe("Call dad");
  expect(session.failure).toBeNull();
  session.stop();
});

test("leaving a title blank gives back the one it had", async () => {
  const { server, session, id } = await editingSession("Call mom");
  const sent = recordMutations();
  session.rename(id, "  ");
  session.commitText(id);
  expect(session.rows.find((row) => row.id === id)?.title).toBe("Call mom");
  session.rename(id, "");
  expect(await session.flush()).toBe(true);
  expect(sent).toEqual([]);
  expect(server.records.get(id)?.draft.title).toBe("Call mom");
  expect(session.retained).toBe(false);
  session.stop();
});

test("a blank step title waits, and leaving it keeps the old title", async () => {
  const { server, session, id } = await editingSession("Pack");
  await session.load(id);
  await session.updateSteps(id, [
    { id: "step-0000000000000001", title: "Socks", completed: false },
  ]);
  const sent = recordMutations();
  vi.useFakeTimers();
  session.renameStep(id, "step-0000000000000001", "");
  await vi.advanceTimersByTimeAsync(2000);
  vi.useRealTimers();
  expect(sent).toEqual([]);
  expect(session.failure).toBeNull();
  session.renameStep(id, "step-0000000000000001", "Shoes");
  expect(await session.flush()).toBe(true);
  const content = server.records.get(id)!.draft.content;
  expect(content.kind === "task" && content.details.steps?.map((step) => step.title)).toEqual([
    "Shoes",
  ]);
  session.renameStep(id, "step-0000000000000001", "");
  expect(await session.flush()).toBe(true);
  expect(session.rows.find((row) => row.id === id)?.steps?.[0]?.title).toBe("Shoes");
  session.stop();
});

test("unchanged text after typing writes nothing", async () => {
  const { session, id } = await editingSession("Same");
  const sent = recordMutations();
  session.rename(id, "Samey");
  session.rename(id, "Same");
  expect(await session.flush()).toBe(true);
  expect(sent).toEqual([]);
  session.stop();
});

test("a pause after a space saves the words as typed, and leaving tidies them", async () => {
  const { server, session, id } = await editingSession("Call");
  vi.useFakeTimers();
  session.rename(id, "Call ");
  await vi.advanceTimersByTimeAsync(2000);
  vi.useRealTimers();
  await session.flush();
  expect(server.records.get(id)?.draft.title).toBe("Call ");
  // The field still reads what was typed, so the next word follows the space.
  expect(session.rows.find((row) => row.id === id)?.title).toBe("Call ");
  session.rename(id, "Call mom ");
  session.commitText(id);
  await session.flush();
  expect(server.records.get(id)?.draft.title).toBe("Call mom");
  session.stop();
});

test("a task reads as saving only while a write to it is on its way", async () => {
  const { server, session, id } = await editingSession("Slow");
  let release!: () => void;
  const gate = new Promise<void>((resolve) => (release = resolve));
  host.call.mockImplementation(async (owner, call) => {
    if (call.kind === "mutate") await gate;
    return server.call(owner, call);
  });
  session.rename(id, "Slower");
  // Typing that has not been sent yet is not a save.
  expect(session.saving(id)).toBe(false);
  const done = session.flush();
  expect(session.saving(id)).toBe(true);
  release();
  await done;
  expect(session.saving(id)).toBe(false);
  session.stop();
});

test("a task announced while its own creation is in flight is not read again", async () => {
  const { resourceTestServer } = await import("$shared/testing/resources/server");
  const { TaskSession } = await import("../tasks.svelte");
  const server = resourceTestServer(profile);
  const reads: string[] = [];
  host.call.mockImplementation(async (owner, call) => {
    if (call.kind === "get") reads.push(call.id);
    const reply = await server.call(owner, call);
    if (call.kind === "mutate" && reply.response.kind === "applied") {
      const { id, revision } = reply.response.record;
      // Native announces the write before the reply reaches the caller.
      host.changed?.({ payload: { profile, kind: "task", id, revision } });
      await settled();
    }
    return reply;
  });
  const session = new TaskSession(profile);
  await session.start();
  await session.create({ title: "Announced" });
  await new Promise((resolve) => setTimeout(resolve, 150));
  expect(reads).toEqual([]);
  expect(session.items.map((item) => item.title)).toEqual(["Announced"]);
  session.stop();
});

/** A create dropped by a discard is still unanswered. The capture made after
 *  it must queue behind that reply, not be folded into it. */
test("a capture made while a discarded create is unanswered is still saved", async () => {
  const { resourceTestServer } = await import("$shared/testing/resources/server");
  const { TaskSession } = await import("../tasks.svelte");
  const server = resourceTestServer(profile);
  let release!: () => void;
  const unanswered = new Promise<void>((resolve) => (release = resolve));
  let sent!: () => void;
  const sentCreate = new Promise<void>((resolve) => (sent = resolve));
  host.call.mockImplementation(async (owner, call) => {
    if (call.kind === "mutate" && call.command.intent.kind === "create") {
      sent();
      await unanswered;
    }
    return server.call(owner, call);
  });
  const session = new TaskSession(profile);
  await session.start();
  const first = session.create({ title: "First" });
  await sentCreate;
  const discarded = session.discard();
  const abandoned = session.create({ title: "Abandoned" });
  const again = session.discard();
  const second = session.create({ title: "Second" });
  release();
  await Promise.allSettled([first, discarded, again, second]);
  expect(await abandoned).toBeNull();
  expect(await second).not.toBeNull();
  expect(await session.flush()).toBe(true);
  const titles = [...server.records.values()].map((record) => record.draft.title).sort();
  expect(titles).toEqual(["First", "Second"]);
  session.stop();
});

test("a capture that fails keeps the words it was sent with for its retry", async () => {
  const { resourceTestServer } = await import("$shared/testing/resources/server");
  const { TaskSession } = await import("../tasks.svelte");
  const server = resourceTestServer(profile);
  let fail = true;
  host.call.mockImplementation(async (owner, call) =>
    call.kind === "mutate" && fail
      ? { profile, response: { kind: "error", error: "unavailable" } }
      : server.call(owner, call),
  );
  const session = new TaskSession(profile);
  await session.start();
  // The composer empties its field as it sends, and gives the words back on failure.
  const saving = session.create({ title: "Buy milk", draft: "Buy milk" });
  session.captureDraft = "";
  expect(await saving).toBeNull();
  session.captureDraft = "Buy milk";
  fail = false;
  await session.retry();
  expect(server.records.size).toBe(1);
  expect(session.captureDraft).toBe("");
  session.stop();
});

test("a short pause mid-sentence is not yet a save", async () => {
  const { session, id } = await editingSession("Write");
  const sent = recordMutations();
  vi.useFakeTimers();
  session.rename(id, "Write the");
  await vi.advanceTimersByTimeAsync(600);
  expect(sent).toEqual([]);
  session.rename(id, "Write the report");
  await vi.advanceTimersByTimeAsync(600);
  expect(sent).toEqual([]);
  await vi.advanceTimersByTimeAsync(500);
  vi.useRealTimers();
  expect(sent).toEqual(["update_task"]);
  session.stop();
});

test("a change from another host survives a write of its own in flight", async () => {
  const { server, session, id } = await editingSession("Race");
  const original = structuredClone(server.records.get(id)!);
  const renamed = structuredClone({
    ...original,
    revision: "3",
    draft: { ...original.draft, title: "Renamed elsewhere" },
  });
  let answer!: () => void;
  const answered = new Promise<void>((resolve) => (answer = resolve));
  host.call.mockImplementation(async (owner, call) => {
    if (call.kind === "mutate") {
      await answered;
      return {
        profile,
        response: {
          kind: "applied",
          request_id: call.command.request_id,
          applied_revision: "2",
          record: { ...original, revision: "2" },
        },
      };
    }
    if (call.kind === "get" && call.id === id)
      return { profile, response: { kind: "record", record: renamed } };
    return server.call(owner, call);
  });
  const write = session.setStatus(id, "done");
  await new Promise((resolve) => setTimeout(resolve, 0));
  host.changed?.({ payload: { profile, kind: "task", id, revision: "3" } });
  answer();
  expect(await write).toBe(true);
  await vi.waitFor(() =>
    expect(session.rows.find((row) => row.id === id)?.title).toBe("Renamed elsewhere"),
  );
  session.stop();
});

test("a write that settles before a later one fails still refreshes totals", async () => {
  const { server, session, id } = await editingSession("Counted first");
  // The creation's own totals refresh is not this test's.
  await new Promise((resolve) => setTimeout(resolve, 150));
  let writes = 0;
  host.call.mockImplementation(async (owner, call) => {
    if (call.kind === "mutate" && ++writes === 2)
      return { profile, response: { kind: "error", error: "unavailable" } };
    return server.call(owner, call);
  });
  const moved = session.setStatus(id, "done");
  const failed = session.setPinned(id, true);
  await Promise.allSettled([moved, failed]);
  // The first write moved a count even though the one behind it failed.
  await new Promise((resolve) => setTimeout(resolve, 150));
  expect(session.failure).toBe("unavailable");
  expect(session.counts.completed).toBe(1);
  session.stop();
});

test("an older totals answer cannot replace newer counts", async () => {
  const { server, session, id } = await editingSession("Counted twice");
  // The creation's own totals refresh is not this test's.
  await new Promise((resolve) => setTimeout(resolve, 150));
  let release!: () => void;
  const held = new Promise<void>((resolve) => (release = resolve));
  let answered!: () => void;
  const landed = new Promise<void>((resolve) => (answered = resolve));
  let overviews = 0;
  host.call.mockImplementation(async (owner, call) => {
    const reply = await server.call(owner, call);
    if (call.kind === "task_overview" && ++overviews === 1) {
      await held;
      answered();
    }
    return reply;
  });
  await session.setStatus(id, "done");
  await vi.waitFor(() => expect(overviews).toBe(1));
  await session.setStatus(id, "open");
  await vi.waitFor(() => expect(overviews).toBe(2));
  await vi.waitFor(() => expect(session.counts.completed).toBe(0));
  // The first, older answer lands after the second, newer one.
  release();
  await landed;
  await settled();
  expect(session.counts.completed).toBe(0);
  session.stop();
});
