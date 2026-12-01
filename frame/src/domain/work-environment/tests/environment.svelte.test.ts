import { beforeEach, expect, test, vi } from "vitest";
import type { WorkCallV1, WorkEnvironmentSnapshot, WorkResponseV1 } from "$shared/ipc/bindings";
const native = vi.hoisted(() => ({
  call: vi.fn(),
  draft: vi.fn(),
  drafts: new Map<string, { text: string; revision: string }>(),
  close: null as null | (() => Promise<boolean>),
  closeTasks: new Set<() => Promise<boolean>>(),
}));
vi.mock("$shared/ipc/bindings", async () => {
  const { mockBindings } = await import("$shared/testing/bindings");
  return mockBindings({
    workCall: (owner, call) =>
      call.kind === "environment" &&
      (call.request.kind === "composer_read" || call.request.kind === "composer_save")
        ? native.draft(owner, call)
        : native.call(owner, call),
  });
});
vi.mock("$shared/ipc/native-events", () => ({
  events: { workEnvironmentChanged: { listen: async () => () => {} } },
}));
vi.mock("$shared/lib/close", () => ({
  registerCloseTask: (task: () => Promise<boolean>) => {
    native.closeTasks.add(task);
    native.close = task;
    return () => {
      native.closeTasks.delete(task);
      if (native.close === task) native.close = [...native.closeTasks].at(-1) ?? null;
    };
  },
}));
const profile = "00000000000000000000000001";
const id = "00000000000000000000000002";
const space = "00000000000000000000000003";
const element = "00000000000000000000000004";
function snapshot(revision = "1", viewRevision = "1"): WorkEnvironmentSnapshot {
  return {
    version: 1,
    id,
    profile,
    space,
    title: "A manual Work",
    lifecycle: "active",
    revision,
    elements: [],
    areas: [],
    view: { revision: viewRevision, x: 0, y: 0, zoom_milli: 1000, placements: [] },
  };
}
function response(reply: WorkResponseV1["reply"]): WorkResponseV1 {
  return { version: 1, profile, reply };
}
function page(selected: string | null = id) {
  return response({
    kind: "environment",
    reply: { kind: "page", works: [], next: null, selected },
  });
}
beforeEach(() => {
  vi.resetModules();
  vi.useRealTimers();
  native.call.mockReset();
  native.draft.mockReset();
  native.drafts.clear();
  native.draft.mockImplementation((owner: string, call: WorkCallV1) => {
    if (
      call.kind !== "environment" ||
      (call.request.kind !== "composer_read" && call.request.kind !== "composer_save")
    )
      throw new Error("Expected composer call");
    const request = call.request;
    const key = `${owner}.${request.space}`;
    let draft = native.drafts.get(key) ?? { text: "", revision: "1" };
    if (request.kind === "composer_save") {
      if (request.expected !== draft.revision)
        return { ...response({ kind: "error", error: "conflict" }), profile: owner };
      draft = { text: request.text, revision: (BigInt(draft.revision) + 1n).toString() };
      native.drafts.set(key, draft);
    }
    return {
      ...response({
        kind: "environment",
        reply: { kind: "composer", draft: { ...draft, profile: owner, space: request.space } },
      }),
      profile: owner,
    };
  });
  native.close = null;
  native.closeTasks.clear();
  vi.stubGlobal("localStorage", memory());
});

test("native composer draft survives replacement of nonpersistent chrome storage", async () => {
  const { WorkEnvironmentSession } = await import("../environment.svelte");
  const first = new WorkEnvironmentSession(profile, space);
  first.composer = "Unsent words that must survive relaunch";
  expect(await native.close?.()).toBe(true);
  first.dispose();
  localStorage.clear();
  const reopened = new WorkEnvironmentSession(profile, space);
  await vi.waitFor(() => expect(reopened.composer).toBe("Unsent words that must survive relaunch"));
  reopened.dispose();
});

function memory(): Storage {
  const held = new Map<string, string>();
  return {
    get length() {
      return held.size;
    },
    key: (index) => [...held.keys()][index] ?? null,
    getItem: (key) => held.get(key) ?? null,
    setItem: (key, value) => void held.set(key, value),
    removeItem: (key) => void held.delete(key),
    clear: () => held.clear(),
  };
}

test("reopens persisted selection without creating an objective or a second Work", async () => {
  const { WorkEnvironmentSession } = await import("../environment.svelte");
  native.call.mockImplementation((_profile: string, call: WorkCallV1) => {
    if (call.kind !== "environment") throw new Error("No objective calls expected");
    if (call.request.kind === "list") return page();
    expect(call.request).toEqual({ kind: "open", id });
    return response({ kind: "environment", reply: { kind: "snapshot", snapshot: snapshot() } });
  });
  const session = new WorkEnvironmentSession(profile, space);
  await session.start("Untitled Work");
  expect(session.snapshot?.id).toBe(id);
  expect(native.call).toHaveBeenCalledTimes(2);
  session.dispose();
});

test("creates an empty persistent environment only after a confirmed empty list", async () => {
  const { WorkEnvironmentSession } = await import("../environment.svelte");
  native.call.mockImplementation((_profile: string, call: WorkCallV1) => {
    if (call.kind !== "environment") throw new Error("No objective calls expected");
    if (call.request.kind === "list") return page(null);
    if (call.request.kind !== "command") throw new Error("Expected creation");
    expect(call.request.intent).toEqual({ kind: "create", space, title: "My Work" });
    return response({
      kind: "environment",
      reply: {
        kind: "applied",
        command: call.request.command,
        applied_revision: "1",
        applied_view_revision: "1",
        replayed: false,
        snapshot: snapshot(),
      },
    });
  });
  const session = new WorkEnvironmentSession(profile, space);
  await session.start("My Work");
  expect(session.snapshot?.elements).toEqual([]);
  expect(session.pending).toBeNull();
  session.dispose();
});

test("a launch onto a used work reuses the one empty draft instead of making another", async () => {
  const { WorkEnvironmentSession } = await import("../environment.svelte");
  const draft = "00000000000000000000000009";
  const summary = (work: string, empty: boolean) => ({
    id: work,
    space,
    title: empty ? "New work" : "Trip",
    lifecycle: "active" as const,
    revision: "1",
    name: null,
    requests: empty ? [] : ["Plan my trip"],
    touched_ms: empty ? "1" : "2",
    opened_ms: empty ? "1" : "2",
    searches: 0,
    pages: 0,
    pictures: 0,
    empty,
  });
  const used = {
    ...snapshot(),
    elements: [
      {
        id: element,
        area: null,
        reference: { kind: "objective" as const, objective: "00000000000000000000000005" },
      },
    ],
  };
  const opened: string[] = [];
  native.call.mockImplementation((_profile: string, call: WorkCallV1) => {
    if (call.kind !== "environment") throw new Error("No objective calls expected");
    if (call.request.kind === "list")
      return response({
        kind: "environment",
        reply: {
          kind: "page",
          works: [summary(id, false), summary(draft, true)],
          next: null,
          selected: id,
        },
      });
    if (call.request.kind !== "open") throw new Error("Nothing should be created");
    opened.push(call.request.id);
    const shown = call.request.id === id ? used : { ...snapshot(), id: draft, title: "New work" };
    return response({ kind: "environment", reply: { kind: "snapshot", snapshot: shown } });
  });
  const session = new WorkEnvironmentSession(profile, space);
  await session.start("New work");
  expect(opened).toEqual([id, draft]);
  expect(session.snapshot?.id).toBe(draft);
  session.dispose();
});

test("a desk holding searches is never taken for an empty work when it opens with no cards", async () => {
  const { WorkEnvironmentSession } = await import("../environment.svelte");
  const desk = "00000000000000000000000009";
  const listed = {
    id: desk,
    space,
    title: "New work",
    lifecycle: "active" as const,
    revision: "1",
    name: null,
    requests: [],
    touched_ms: "1",
    opened_ms: "3",
    searches: 2,
    pages: 1,
    pictures: 1,
    empty: false,
  };
  for (const works of [[listed], []]) {
    native.call.mockImplementation((_profile: string, call: WorkCallV1) => {
      if (call.kind !== "environment") throw new Error("No objective calls expected");
      if (call.request.kind === "list")
        return response({
          kind: "environment",
          reply: { kind: "page", works, next: null, selected: desk },
        });
      if (call.request.kind !== "open") throw new Error("Nothing should be created");
      return response({
        kind: "environment",
        reply: { kind: "snapshot", snapshot: { ...snapshot(), id: desk, title: "New work" } },
      });
    });
    const session = new WorkEnvironmentSession(profile, space);
    await session.start("New work");
    expect(session.snapshot?.id).toBe(desk);
    // What only the list says is kept from it; a work it has not listed says nothing yet.
    expect(session.works.find((work) => work.id === desk)).toMatchObject(
      works.length
        ? { empty: false, opened_ms: "3", searches: 2, pages: 1, pictures: 1 }
        : { empty: false, opened_ms: "0", searches: 0, pages: 0, pictures: 0 },
    );
    session.dispose();
  }
});

test("keeps unknown mutation operands across hide/show and retries their exact command", async () => {
  const { WorkEnvironmentSession } = await import("../environment.svelte");
  let saved = snapshot("9007199254740993", "7");
  let lost = true;
  const mutations: WorkCallV1[] = [];
  native.call.mockImplementation((_profile: string, call: WorkCallV1) => {
    if (call.kind !== "environment") throw new Error("Unexpected call");
    if (call.request.kind === "list") return page();
    if (call.request.kind !== "command")
      return response({ kind: "environment", reply: { kind: "snapshot", snapshot: saved } });
    mutations.push(call);
    if (lost) {
      lost = false;
      return Promise.reject(new Error("lost reply"));
    }
    saved = {
      ...saved,
      revision: "9007199254740994",
      elements: [{ id: element, area: null, reference: { kind: "browser", tab: "retained-tab" } }],
    };
    return response({
      kind: "environment",
      reply: {
        kind: "applied",
        command: call.request.command,
        applied_revision: saved.revision,
        applied_view_revision: "7",
        replayed: true,
        snapshot: saved,
      },
    });
  });
  const session = new WorkEnvironmentSession(profile, space);
  await session.start("Untitled");
  expect(
    await session.edit({
      kind: "add",
      reference: { kind: "browser", tab: "retained-tab" },
      area: null,
    }),
  ).toBe(false);
  expect(session.delivery).toBe("unknown");
  const pending = session.pending;
  session.stopObserving();
  await session.start("Untitled");
  expect(mutations[0]).toEqual(mutations[1]);
  expect(pending?.kind === "command" ? pending.intent : null).toMatchObject({
    expected: "9007199254740993",
  });
  expect(session.snapshot?.elements[0]?.reference).toEqual({
    kind: "browser",
    tab: "retained-tab",
  });
  session.dispose();
});

test("checkpoints use view revision and retain local arrangement on conflict", async () => {
  const { WorkEnvironmentSession } = await import("../environment.svelte");
  native.call.mockImplementation((_profile: string, call: WorkCallV1) => {
    if (call.kind !== "environment") throw new Error("Unexpected call");
    if (call.request.kind === "list") return page();
    if (call.request.kind !== "checkpoint")
      return response({
        kind: "environment",
        reply: { kind: "snapshot", snapshot: snapshot("91", "7") },
      });
    expect(call.request).toMatchObject({
      kind: "checkpoint",
      id,
      expected: "7",
      view: { revision: "7" },
    });
    expect(call.request).not.toHaveProperty("command");
    return response({ kind: "error", error: "conflict" });
  });
  const session = new WorkEnvironmentSession(profile, space);
  await session.start("Untitled");
  session.checkpoint({ ...snapshot().view, x: 42 });
  expect(await session.flushView()).toBe(false);
  expect(session.viewDraft?.view.x).toBe(42);
  expect(session.delivery).toBe("conflict");
  session.dispose();
});

test("rejects a cross-Space or wrong-command reply without claiming mutation completion", async () => {
  const { WorkEnvironmentSession } = await import("../environment.svelte");
  native.call.mockImplementation((_profile: string, call: WorkCallV1) => {
    if (call.kind !== "environment") throw new Error("Unexpected call");
    if (call.request.kind === "list") return page();
    if (call.request.kind !== "command")
      return response({ kind: "environment", reply: { kind: "snapshot", snapshot: snapshot() } });
    return response({
      kind: "environment",
      reply: {
        kind: "applied",
        command: "wrong",
        applied_revision: "2",
        applied_view_revision: "1",
        replayed: false,
        snapshot: { ...snapshot("2"), space: "another-space" },
      },
    });
  });
  const session = new WorkEnvironmentSession(profile, space);
  await session.start("Untitled");
  expect(await session.edit({ kind: "rename", title: "Changed" })).toBe(false);
  expect(session.pending).not.toBeNull();
  expect(session.snapshot?.title).toBe("A manual Work");
  session.dispose();
});

test.each([false, true])(
  "unknown checkpoint retains exact identity and later gestures (remote advanced: %s)",
  async (advanced) => {
    const { WorkEnvironmentSession } = await import("../environment.svelte");
    const session = new WorkEnvironmentSession(profile, space);
    session.snapshot = snapshot("91", "7");
    const calls: WorkCallV1[] = [];
    native.call.mockImplementation((_profile: string, call: WorkCallV1) => {
      calls.push(call);
      if (call.kind !== "environment" || call.request.kind !== "checkpoint")
        throw new Error("Only checkpoints expected");
      const request = call.request;
      if (calls.length === 1) throw new Error("lost receipt");
      const applied = String(BigInt(request.expected) + 1n);
      return response({
        kind: "environment",
        reply: {
          kind: "checkpointed",
          expected: request.expected,
          applied_view_revision: applied,
          replayed: calls.length === 2,
          snapshot: snapshot("91", advanced ? "10" : applied),
        },
      });
    });
    session.checkpoint({ ...snapshot().view, x: 42 });
    expect(await session.flushView()).toBe(false);
    const pending = session.pending;
    session.checkpoint({ ...snapshot().view, x: 84 });
    expect(await session.edit({ kind: "rename", title: "Blocked" })).toBe(false);
    expect(calls).toHaveLength(1);
    expect(session.pending).toBe(pending);
    expect(await session.retry()).toBe(true);
    expect(calls[0]).toEqual(calls[1]);
    expect(session.viewDraft?.view).toMatchObject({ revision: "8", x: 84 });
    if (advanced) {
      expect(session.delivery).toBe("conflict");
      expect(await session.flushView()).toBe(false);
      expect(await session.create("Blocked")).toBe(false);
      expect(calls).toHaveLength(2);
    } else {
      expect(await session.flushView()).toBe(true);
      expect(calls[2]).toMatchObject({
        request: { kind: "checkpoint", expected: "8", view: { revision: "8", x: 84 } },
      });
      expect(session.snapshot?.view.revision).toBe("9");
      expect(session.viewDraft).toBeNull();
    }
    session.dispose();
  },
);

test("mismatched checkpoint receipt retains unknown operands and draft", async () => {
  const { WorkEnvironmentSession } = await import("../environment.svelte");
  const session = new WorkEnvironmentSession(profile, space);
  session.snapshot = snapshot("91", "7");
  native.call.mockResolvedValue(
    response({
      kind: "environment",
      reply: {
        kind: "checkpointed",
        expected: "6",
        applied_view_revision: "8",
        replayed: true,
        snapshot: snapshot("91", "8"),
      },
    }),
  );
  session.checkpoint({ ...snapshot().view, x: 42 });
  expect(await session.flushView()).toBe(false);
  expect(session.delivery).toBe("unknown");
  expect(session.pending).toMatchObject({ kind: "checkpoint", expected: "7" });
  expect(session.viewDraft?.view.x).toBe(42);
  expect(session.snapshot.view.revision).toBe("7");
  session.dispose();
});

test("a checkpoint reply with a newer remote view cannot release a queued semantic mutation", async () => {
  const { WorkEnvironmentSession } = await import("../environment.svelte");
  const session = new WorkEnvironmentSession(profile, space);
  session.snapshot = snapshot("91", "7");
  let resolve!: (value: WorkResponseV1) => void;
  native.call.mockImplementation(
    () =>
      new Promise<WorkResponseV1>((done) => {
        resolve = done;
      }),
  );
  session.checkpoint({ ...snapshot().view, x: 42 });
  const editing = session.edit({ kind: "rename", title: "Must wait" });
  await vi.waitFor(() => expect(native.call).toHaveBeenCalledTimes(1));
  session.checkpoint({ ...snapshot().view, x: 84 });
  resolve(
    response({
      kind: "environment",
      reply: {
        kind: "checkpointed",
        expected: "7",
        applied_view_revision: "8",
        replayed: true,
        snapshot: snapshot("91", "10"),
      },
    }),
  );
  expect(await editing).toBe(false);
  expect(session.delivery).toBe("conflict");
  expect(session.viewDraft?.view.x).toBe(84);
  expect(native.call).toHaveBeenCalledTimes(1);
  session.dispose();
});

test("a refused arrangement save releases the draft and lets the saved arrangement stand", async () => {
  const { WorkEnvironmentSession } = await import("../environment.svelte");
  native.call.mockImplementation((_profile: string, call: WorkCallV1) => {
    if (call.kind !== "environment") throw new Error("Unexpected call");
    if (call.request.kind === "list") return page();
    if (call.request.kind === "checkpoint") return response({ kind: "error", error: "invalid" });
    return response({
      kind: "environment",
      reply: { kind: "snapshot", snapshot: snapshot("91", "7") },
    });
  });
  const session = new WorkEnvironmentSession(profile, space);
  await session.start("Untitled");
  session.checkpoint({ ...snapshot().view, x: 42 });
  expect(await session.flushView()).toBe(true);
  expect(session.viewDraft).toBeNull();
  expect(session.pending).toBeNull();
  await vi.waitFor(() => expect(session.delivery).toBe("ready"));
  expect(native.call.mock.calls.at(-1)?.[1]).toMatchObject({ request: { kind: "read", id } });
  expect(await session.open(id)).toBe(true);
  session.dispose();
});

test("a busy refusal retries the arrangement save before releasing it", async () => {
  vi.useFakeTimers();
  try {
    const { WorkEnvironmentSession } = await import("../environment.svelte");
    let checkpoints = 0;
    native.call.mockImplementation((_profile: string, call: WorkCallV1) => {
      if (call.kind !== "environment") throw new Error("Unexpected call");
      if (call.request.kind === "list") return page();
      if (call.request.kind !== "checkpoint")
        return response({
          kind: "environment",
          reply: { kind: "snapshot", snapshot: snapshot("91", "7") },
        });
      checkpoints += 1;
      if (checkpoints < 2) return response({ kind: "error", error: "capacity" });
      return response({
        kind: "environment",
        reply: {
          kind: "checkpointed",
          expected: "7",
          applied_view_revision: "8",
          replayed: false,
          snapshot: snapshot("91", "8"),
        },
      });
    });
    const session = new WorkEnvironmentSession(profile, space);
    await session.start("Untitled");
    session.checkpoint({ ...snapshot().view, x: 42 });
    expect(await session.flushView()).toBe(false);
    expect(session.viewDraft?.view.x).toBe(42);
    expect(session.failure).toBeNull();
    await vi.advanceTimersByTimeAsync(1500);
    expect(checkpoints).toBe(2);
    expect(session.viewDraft).toBeNull();
    expect(session.snapshot?.view.revision).toBe("8");
    session.dispose();
  } finally {
    vi.useRealTimers();
  }
});

test("words in the ask bar settle natively before close and return after relaunch", async () => {
  const { WorkEnvironmentSession } = await import("../environment.svelte");
  native.call.mockImplementation((_profile: string, call: WorkCallV1) => {
    if (call.kind !== "environment") throw new Error("Unexpected call");
    if (call.request.kind === "list") return page();
    return response({ kind: "environment", reply: { kind: "snapshot", snapshot: snapshot() } });
  });
  const session = new WorkEnvironmentSession(profile, space);
  await session.start("Untitled");
  session.composer = "Compare the two plans";
  session.objectiveToAttach = "00000000000000000000000007";

  // Closing flushes the debounce and waits for the native receipt.
  expect(await native.close?.()).toBe(true);
  expect(native.drafts.get(`${profile}.${space}`)?.text).toBe("Compare the two plans");

  const relaunched = new WorkEnvironmentSession(profile, space);
  await vi.waitFor(() => expect(relaunched.composer).toBe("Compare the two plans"));
  expect(relaunched.objectiveToAttach).toBeNull();
  const elsewhere = new WorkEnvironmentSession(profile, "00000000000000000000000009");
  expect(elsewhere.composer).toBe("");
  session.dispose();
  relaunched.dispose();
  elsewhere.dispose();
});

test("typing is kept once it pauses, and clearing settles a native tombstone", async () => {
  vi.useFakeTimers();
  const { WorkEnvironmentSession } = await import("../environment.svelte");
  const session = new WorkEnvironmentSession(profile, space);
  session.composer = "Plan";
  session.composer = "Plan a trip";
  expect(localStorage.length).toBe(0);
  await vi.advanceTimersByTimeAsync(600);
  expect(native.drafts.get(`${profile}.${space}`)?.text).toBe("Plan a trip");
  session.composer = "";
  expect(await session.flushComposer()).toBe(true);
  expect(native.drafts.get(`${profile}.${space}`)?.text).toBe("");
  expect(localStorage.length).toBe(0);
  session.dispose();
});

test("a close still waits for a Work save that has not landed", async () => {
  const { WorkEnvironmentSession } = await import("../environment.svelte");
  native.call.mockImplementation((_profile: string, call: WorkCallV1) => {
    if (call.kind !== "environment") throw new Error("Unexpected call");
    if (call.request.kind === "list") return page();
    if (call.request.kind !== "checkpoint")
      return response({ kind: "environment", reply: { kind: "snapshot", snapshot: snapshot() } });
    return response({ kind: "error", error: "conflict" });
  });
  const session = new WorkEnvironmentSession(profile, space);
  await session.start("Untitled");
  session.composer = "Words that are kept";
  session.checkpoint({ ...snapshot().view, x: 42 });

  expect(await native.close?.()).toBe(false);
  session.dispose();
});

test("a deleted space takes the words in its ask bar with it", async () => {
  const { environmentSession } = await import("../environment.svelte");
  const { forgetDrafts, readDraft } = await import("$shared/lib/drafts");
  const live = environmentSession(profile, space)!;
  live.composer = "Words in a space about to go";

  forgetDrafts(profile, space);

  expect(live.composer).toBe("");
  expect(readDraft("work-composer", [profile, space])).toBeNull();
});

test("deleted scopes retire their cache entries and close tasks without further native writes", async () => {
  vi.useFakeTimers();
  const { environmentSession } = await import("../environment.svelte");
  const { forgetDrafts } = await import("$shared/lib/drafts");
  for (let index = 1; index <= 24; index++) {
    const within = String(index).padStart(26, "0");
    const session = environmentSession(profile, within);
    expect(session, "deleted scope must not consume a permanent cache slot").not.toBeNull();
    await session!.flushComposer();
    session!.composer = `deleted words ${index}`;
    forgetDrafts(profile, within);
    const count = native.draft.mock.calls.length;
    await vi.advanceTimersByTimeAsync(600);
    await session!.resolveComposer("retry");
    session!.dispose();
    expect(native.draft).toHaveBeenCalledTimes(count);
    expect(session!.composer).toBe("");
    expect(session!.disposable).toBe(true);
    expect(native.closeTasks.size).toBe(0);
  }
  const next = environmentSession(profile, space)!;
  expect(next).not.toBeNull();
  expect(await native.close?.()).toBe(true);
  forgetDrafts(profile);
  expect(native.closeTasks.size).toBe(0);
});

test("retirement releases an already captured close task and ignores its late save receipt", async () => {
  const { environmentSession } = await import("../environment.svelte");
  const { forgetDrafts } = await import("$shared/lib/drafts");
  const session = environmentSession(profile, space)!;
  await session.flushComposer();
  let settle!: (reply: WorkResponseV1) => void;
  native.draft.mockImplementationOnce(
    () =>
      new Promise<WorkResponseV1>((resolve) => {
        settle = resolve;
      }),
  );
  session.composer = "scope deleted while this save is in flight";
  const closing = native.close!();
  await vi.waitFor(() => expect(settle).toBeTypeOf("function"));
  forgetDrafts(profile, space);
  const count = native.draft.mock.calls.length;
  settle(
    response({
      kind: "environment",
      reply: {
        kind: "composer",
        draft: {
          profile,
          space,
          revision: "2",
          text: "scope deleted while this save is in flight",
        },
      },
    }),
  );
  expect(await closing).toBe(true);
  expect(session.composer).toBe("");
  expect(session.composerFailure).toBeNull();
  expect(native.closeTasks.size).toBe(0);
  expect(await session.resolveComposer("load")).toBe(false);
  expect(native.draft).toHaveBeenCalledTimes(count);
});

test("unresolved live composer failures remain protected while only deleted scopes release capacity", async () => {
  const { environmentSession } = await import("../environment.svelte");
  const { forgetDrafts } = await import("$shared/lib/drafts");
  const scopes = Array.from({ length: 16 }, (_, index) => String(index + 1).padStart(26, "0"));
  const live = [];
  for (const within of scopes) {
    const session = environmentSession(profile, within)!;
    await session.flushComposer();
    session.composer = `unresolved ${within}`;
    native.draft.mockResolvedValueOnce(response({ kind: "error", error: "outcome_unknown" }));
    expect(await session.flushComposer()).toBe(false);
    live.push(session);
  }
  const seventeenth = "00000000000000000000000017";
  expect(environmentSession(profile, seventeenth)).toBeNull();
  forgetDrafts(profile, scopes[0]);
  expect(environmentSession(profile, seventeenth)).not.toBeNull();
  expect(environmentSession(profile, scopes[1]!)).toBe(live[1]);
  expect(live[1]!.composer).toBe(`unresolved ${scopes[1]}`);
  expect(live[1]!.composerFailure).toBe("outcome_unknown");
  expect(live[1]!.disposable).toBe(false);
  expect(await Promise.all([...native.closeTasks].map((close) => close()))).toContain(false);
  forgetDrafts(profile);
  expect(native.closeTasks.size).toBe(0);
});

test("a confirmed desk mounts read-only and rejects the reply from a desk left behind", async () => {
  const other = "00000000000000000000000021";
  const { environmentSession } = await import("../environment.svelte");
  const first = environmentSession(profile, space, id)!;
  const next = environmentSession(profile, space, other)!;
  const admitted = (owner: string) =>
    response({
      kind: "environment",
      reply: { kind: "snapshot", snapshot: { ...snapshot(), id: owner } },
    });
  let answer: ((value: WorkResponseV1) => void) | undefined;
  native.call.mockImplementation((_profile: string, call: WorkCallV1) => {
    expect(call.kind).toBe("environment");
    if (call.kind !== "environment" || call.request.kind !== "read_selected")
      throw new Error("Mount must only read the confirmed selection");
    return call.request.id === id ? new Promise((resolve) => (answer = resolve)) : admitted(other);
  });
  const opening = first.start("Unused");
  await vi.waitFor(() => expect(answer).toBeDefined());
  first.stopObserving();
  expect(first.snapshot).toBeNull();
  await next.start("Unused");
  expect(next.snapshot?.id).toBe(other);
  answer?.(admitted(id));
  await opening;
  expect(first.snapshot).toBeNull();
  expect(next.snapshot?.id).toBe(other);
  expect(native.call.mock.calls.map(([, call]) => call.request)).toEqual([
    { kind: "read_selected", id },
    { kind: "read_selected", id: other },
  ]);
  next.dispose();
  first.dispose();
});

test("a desk camera refused for a stale revision is written again on the latest, keeping native's arrangement", async () => {
  const { environmentSession } = await import("../environment.svelte");
  const placed = { element, x: 10, y: 20, width: 320, height: 200 };
  let stored = snapshot();
  const writes: WorkCallV1[] = [];
  native.call.mockImplementation((_profile: string, call: WorkCallV1) => {
    if (call.kind !== "environment") throw new Error("Unexpected call");
    const { request } = call;
    if (request.kind === "read_selected")
      return response({ kind: "environment", reply: { kind: "snapshot", snapshot: stored } });
    if (request.kind !== "checkpoint") throw new Error("Unexpected request");
    writes.push(call);
    if (request.expected !== stored.view.revision)
      return response({ kind: "error", error: "conflict" });
    const applied = (BigInt(request.expected) + 1n).toString();
    stored = { ...stored, view: { ...request.view, revision: applied } };
    return response({
      kind: "environment",
      reply: {
        kind: "checkpointed",
        expected: request.expected,
        applied_view_revision: applied,
        replayed: false,
        snapshot: stored,
      },
    });
  });
  const desk = environmentSession(profile, space, id)!;
  await desk.start("Unused");
  stored = { ...stored, view: { ...stored.view, revision: "2", placements: [placed] } };
  desk.checkpoint({ ...desk.snapshot!.view, x: 42, y: -7, zoom_milli: 1250 });
  expect(await desk.flushView()).toBe(false);
  await vi.waitFor(() => expect(stored.view.revision).toBe("3"));
  expect(stored.view).toMatchObject({ x: 42, y: -7, zoom_milli: 1250, placements: [placed] });
  expect(writes.map((call) => call.kind === "environment" && call.request)).toMatchObject([
    { kind: "checkpoint", expected: "1" },
    { kind: "checkpoint", expected: "2" },
  ]);
  expect(desk.delivery).toBe("ready");
  expect(desk.failure).toBeNull();
  desk.dispose();
});

function deskNative(stored: { current: WorkEnvironmentSnapshot }, writes: WorkCallV1[]) {
  native.call.mockImplementation((_profile: string, call: WorkCallV1) => {
    if (call.kind !== "environment") throw new Error("Unexpected call");
    const { request } = call;
    if (request.kind === "read_selected")
      return response({
        kind: "environment",
        reply: { kind: "snapshot", snapshot: stored.current },
      });
    if (request.kind !== "checkpoint") throw new Error("Unexpected request");
    writes.push(call);
    if (request.expected !== stored.current.view.revision)
      return response({ kind: "error", error: "conflict" });
    const applied = (BigInt(request.expected) + 1n).toString();
    stored.current = { ...stored.current, view: { ...request.view, revision: applied } };
    return response({
      kind: "environment",
      reply: {
        kind: "checkpointed",
        expected: request.expected,
        applied_view_revision: applied,
        replayed: false,
        snapshot: stored.current,
      },
    });
  });
}

test("a desk arrangement refused for a change native made is laid over the latest without a conflict", async () => {
  const { environmentSession } = await import("../environment.svelte");
  const mine = { element, x: 10, y: 20, width: 320, height: 200 };
  const card = { element: "00000000000000000000000005", x: 600, y: 40, width: 120, height: 80 };
  const stored = { current: { ...snapshot(), view: { ...snapshot().view, placements: [mine] } } };
  const writes: WorkCallV1[] = [];
  deskNative(stored, writes);
  const desk = environmentSession(profile, space, id)!;
  await desk.start("Unused");
  const deliveries: string[] = [];
  const stop = $effect.root(() => {
    $effect(() => void deliveries.push(desk.delivery));
  });
  stored.current = {
    ...stored.current,
    view: { ...stored.current.view, revision: "2", placements: [mine, card] },
  };
  const moved = { ...mine, x: 400 };
  desk.checkpoint({ ...desk.snapshot!.view, placements: [moved], x: 30 });
  await desk.flushView();
  await vi.waitFor(() => expect(stored.current.view.revision).toBe("3"));
  expect(stored.current.view).toMatchObject({ x: 30, placements: [moved, card] });
  expect(writes.map((call) => call.kind === "environment" && call.request)).toMatchObject([
    { kind: "checkpoint", expected: "1" },
    { kind: "checkpoint", expected: "2" },
  ]);
  await vi.waitFor(() => expect(desk.viewDraft).toBeNull());
  expect(desk.delivery).toBe("ready");
  expect(desk.failure).toBeNull();
  expect(deliveries).not.toContain("conflict");
  stop();
  desk.dispose();
});

test("a desk arrangement both sides changed differently still reports the conflict", async () => {
  const { environmentSession } = await import("../environment.svelte");
  const mine = { element, x: 10, y: 20, width: 320, height: 200 };
  const stored = { current: { ...snapshot(), view: { ...snapshot().view, placements: [mine] } } };
  const writes: WorkCallV1[] = [];
  deskNative(stored, writes);
  const desk = environmentSession(profile, space, id)!;
  await desk.start("Unused");
  stored.current = {
    ...stored.current,
    view: { ...stored.current.view, revision: "2", placements: [{ ...mine, y: 900 }] },
  };
  desk.checkpoint({ ...desk.snapshot!.view, placements: [{ ...mine, x: 400 }] });
  expect(await desk.flushView()).toBe(false);
  await vi.waitFor(() => expect(desk.delivery).toBe("conflict"));
  expect(desk.failure).toBe("conflict");
  expect(desk.viewDraft?.view.placements).toEqual([{ ...mine, x: 400 }]);
  expect(writes).toHaveLength(1);
  expect(stored.current.view.placements).toEqual([{ ...mine, y: 900 }]);
  desk.dispose();
});

test("a merge keeps remote additions, removals and focus unless the person changed the same thing", async () => {
  const { mergeView } = await import("../environment.svelte");
  const a = { element, x: 0, y: 0, width: 120, height: 80 };
  const b = { ...a, element: "00000000000000000000000005" };
  const c = { ...a, element: "00000000000000000000000006" };
  const area = { area: "00000000000000000000000007", x: 0, y: 0, width: 400, height: 300 };
  const base = { ...snapshot().view, placements: [a, b], areas: [area] };
  const remote = {
    ...base,
    revision: "4",
    placements: [a, c],
    focus: { kind: "area" as const, area: area.area },
  };
  expect(
    mergeView(base, { ...base, placements: [{ ...a, x: 50 }, b], areas: [] }, remote),
  ).toMatchObject({
    revision: "4",
    placements: [{ ...a, x: 50 }, c],
    areas: [],
    focus: { kind: "area", area: area.area },
  });
  expect(mergeView(base, { ...base, placements: [a, { ...b, x: 9 }] }, remote)).toBeNull();
  expect(mergeView(base, { ...base, focus: { kind: "element", element } }, remote)).toBeNull();
  expect(mergeView(base, { ...base, placements: [a] }, remote)).toMatchObject({
    placements: [a, c],
  });
});
