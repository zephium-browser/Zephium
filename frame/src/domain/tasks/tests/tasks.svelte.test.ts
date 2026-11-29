import { afterEach, beforeEach, expect, test, vi } from "vitest";
import type { ResourceCall_Deserialize } from "$shared/ipc/bindings";
import type { ResourceCall } from "$shared/ipc/resource-wire";
import type { eventHub } from "$shared/testing/event-hub";
import { resourceTestServer, taskRecord } from "$shared/testing/resources/server";

const host = vi.hoisted(() => ({
  resource: null as null | ((profile: string, call: ResourceCall_Deserialize) => Promise<unknown>),
  parse: null as null | ((profile: string, input: unknown) => Promise<unknown>),
  hub: null as null | ReturnType<typeof eventHub<"systemChanged" | "resourceChanged">>,
  settle: vi.fn(),
}));
vi.mock("$shared/ipc/bindings", async () => {
  const { mockBindings } = await import("$shared/testing/bindings");
  return mockBindings({
    resourceCall: (profile, call) => host.resource!(profile, call) as never,
    captureParse: (profile, input) => host.parse!(profile, input) as never,
  });
});
vi.mock("$shared/ipc/native-events", async () => {
  const { eventHub } = await import("$shared/testing/event-hub");
  host.hub = eventHub("systemChanged", "resourceChanged");
  return { events: host.hub.events };
});
vi.mock("$domain/operations", () => ({ settle: host.settle }));
vi.mock("$shared/lib/close", () => ({ registerCloseTask: () => () => {} }));

const {
  CaptureReader,
  ProjectsSession,
  TaskDetailSession,
  TaskSession,
  TaskViewSession,
  TaskWrites,
  TodayCounts,
  field,
  joinSections,
  parseCapture,
  progress,
} = await import("..");
const { readPage, submit } = await import("../transport");

const profile = "01J9ZQ3V6Q4M8Y2K7T5R1N0B3P";
const TODAY = "2026-11-29";
let server: ReturnType<typeof resourceTestServer>;
let calls: ResourceCall[];

beforeEach(() => {
  server = resourceTestServer(profile);
  calls = [];
  host.resource = (owner, call) => {
    calls.push(call as unknown as ResourceCall);
    return server.call(owner, call);
  };
  host.settle.mockReset();
});
afterEach(() => vi.useRealTimers());

const reads = (kind: ResourceCall["kind"]) => calls.filter((call) => call.kind === kind).length;
const flush = () => new Promise((resolve) => setTimeout(resolve, 0));
const system = (topics: string[], extra: object = {}) =>
  host.hub!.emit("systemChanged", { profile, topics, counts: null, today: null, ...extra });
/** A reply held until the test lets it go. */
function held() {
  let release!: () => void;
  const gate = new Promise<void>((resolve) => (release = resolve));
  return { gate, release };
}

test("a malformed or foreign reply reads as unavailable, a refusal as itself", async () => {
  host.resource = async () => ({ profile, response: { sections: [] } });
  expect(await readPage(profile, query())).toEqual({ ok: false, error: "unavailable" });
  host.resource = async () => ({ profile, response: { kind: "task_page", sections: "x" } });
  expect(await readPage(profile, query())).toEqual({ ok: false, error: "unavailable" });
  host.resource = async () => ({
    profile: "someone-else",
    response: { kind: "task_page", sections: [], counts: {}, next: null },
  });
  expect(await readPage(profile, query())).toEqual({ ok: false, error: "unavailable" });
  host.resource = async () => ({ profile, response: { kind: "error", error: "tasks_off" } });
  expect(await readPage(profile, query())).toEqual({ ok: false, error: "tasks_off" });
});

function query() {
  return {
    view: "today" as const,
    today: TODAY,
    area: null,
    project: null,
    search: "",
    after: null,
    limit: 50,
  };
}

test("a busy write is sent again as the same request, and a reply to another is not trusted", async () => {
  vi.useFakeTimers();
  const requests: string[] = [];
  let busy = 1;
  host.resource = async (owner, call) => {
    const sent = call as unknown as ResourceCall;
    if (sent.kind === "mutate") {
      requests.push(sent.command.request_id);
      if (busy-- > 0) return { profile, response: { kind: "error", error: "capacity" } };
    }
    calls.push(sent);
    return server.call(owner, call);
  };
  const draft = taskRecord("x", "Water the plants", { area: null }).draft;
  const written = submit(profile, { kind: "create", draft: draft as never }, "request-1");
  await vi.advanceTimersByTimeAsync(600);
  expect((await written).kind).toBe("applied");
  expect(requests).toEqual(["request-1", "request-1"]);
  // The durable reply releases native's receipt.
  expect(calls.some((call) => call.kind === "acknowledge")).toBe(true);

  host.resource = async () => ({
    profile,
    response: {
      kind: "applied",
      request_id: "another",
      applied_revision: "1",
      record: taskRecord("y", "Other"),
    },
  });
  // Unanswered as asked, it is asked again as the same request, then left uncertain.
  const uncertain = submit(profile, { kind: "create", draft: draft as never }, "mine");
  await vi.advanceTimersByTimeAsync(7000);
  expect(await uncertain).toEqual({ kind: "refused", error: "outcome_unknown" });
});

test("a view drops the reply to a scope it has left", async () => {
  server.records.set("a", taskRecord("a", "Due today", { due_date: TODAY }));
  server.records.set("b", taskRecord("b", "In the inbox", { area: null }));
  const gate = held();
  host.resource = async (owner, call) => {
    const sent = call as unknown as ResourceCall;
    if (sent.kind === "list_tasks" && sent.query.view === "today") await gate.gate;
    return server.call(owner, call);
  };
  const view = new TaskViewSession(profile, { view: "today" }, () => TODAY);
  const started = view.start();
  await flush();
  view.setScope({ view: "inbox" });
  await flush();
  gate.release();
  await started;
  await flush();
  expect(view.rows.map((row) => row.id)).toEqual(["b"]);
  view.dispose();
});

test("a burst of system changes costs at most two reads, and others are not heard", async () => {
  const view = new TaskViewSession(profile, { view: "search" }, () => TODAY);
  await view.start();
  const before = reads("list_tasks");
  for (let n = 0; n < 6; n++) system(["tasks"]);
  system(["inbox"]);
  host.hub!.emit("systemChanged", { profile: "other", topics: ["tasks"] });
  host.hub!.emit("systemChanged", null);
  host.hub!.emit("systemChanged", { profile, topics: "tasks" });
  await flush();
  await flush();
  expect(reads("list_tasks") - before).toBe(2);
  view.dispose();
  // Disposed, it hears nothing more.
  system(["tasks"]);
  await flush();
  expect(reads("list_tasks") - before).toBe(2);
});

test("a later page continues the section the earlier one ended in", () => {
  const row = (id: string) => ({ id }) as never;
  const joined = joinSections(
    [
      { key: "overdue", total: 1, rows: [row("a")] },
      { key: "today", total: 3, rows: [row("b")] },
    ],
    [
      { key: "today", total: 3, rows: [row("b"), row("c")] },
      { key: "ready", total: 1, rows: [row("d")] },
    ],
  );
  expect(
    joined.map((section) => [section.key, section.rows.map((one) => (one as { id: string }).id)]),
  ).toEqual([
    ["overdue", ["a"]],
    ["today", ["b", "c"]],
    ["ready", ["d"]],
  ]);
});

test("a refused write is kept for the surface and a deferred one stays pending", async () => {
  server.records.set("a", taskRecord("a", "Ship it"));
  const writes = new TaskWrites(profile);
  const refused = writes.update("a", [field.state("running")]);
  expect(writes.pending("a", "status")).toBe(true);
  expect(await refused).toEqual({ kind: "refused", error: "set_by_zephium" });
  expect(writes.pending("a")).toBe(false);
  expect(writes.failure("a")?.error).toBe("set_by_zephium");
  // Nothing was written.
  expect(server.records.get("a")!.revision).toBe("1");

  host.resource = async (owner, call) => {
    const sent = call as unknown as ResourceCall;
    if (sent.kind === "mutate")
      return { profile, response: { kind: "deferred", operation: "op-1" } };
    return server.call(owner, call);
  };
  host.settle.mockResolvedValue({ outcome: "failed", reason: "timeout" });
  expect(await writes.complete("a", "1")).toEqual({ kind: "pending", operation: "op-1" });
  host.settle.mockResolvedValue({ outcome: "applied", disposition: null });
  expect(await writes.complete("a", "1")).toEqual({ kind: "settled" });
  expect(writes.failure("a")).toBeNull();
});

test("an opened task that is gone says so, and older activity pages in", async () => {
  const detail = new TaskDetailSession(profile, "missing");
  await detail.start();
  expect(detail.state).toBe("gone");
  detail.dispose();

  server.records.set("a", taskRecord("a", "Plan the trip"));
  const entry = (at: string) => ({ at, kind: "comment", text: at }) as never;
  host.resource = async (owner, call) => {
    const sent = call as unknown as ResourceCall;
    const reply = await server.read(owner, sent);
    if (sent.kind === "get_task" && reply.response.kind === "task_detail")
      reply.response.detail.activity = { entries: [entry("3"), entry("2")], before: "2" };
    if (sent.kind === "task_activity")
      return {
        profile,
        response: {
          kind: "task_activity",
          page: { entries: [entry("2"), entry("1")], before: null },
        },
      };
    return reply;
  };
  const opened = new TaskDetailSession(profile, "a");
  await opened.start();
  expect(opened.state).toBe("ready");
  expect(opened.moreActivity).toBe(true);
  await opened.loadOlderActivity();
  expect(opened.activity.map((one) => (one as { at: string }).at)).toEqual(["1", "2", "3"]);
  expect(opened.moreActivity).toBe(false);

  // A reply naming another task is not this task's.
  host.resource = async (owner, call) => {
    const reply = (await server.call(owner, call)) as {
      response: { detail?: { row: { id: string } } };
    };
    if (reply.response.detail) reply.response.detail.row.id = "b";
    return reply;
  };
  await opened.refresh();
  expect(opened.state).toBe("ready");
  expect(opened.error).toBe("unavailable");
  opened.dispose();
});

test("a capture line read as it is typed drops a reading overtaken by the next", async () => {
  const gates: (() => void)[] = [];
  host.parse = (_owner, input) =>
    new Promise((resolve) =>
      gates.push(() =>
        resolve({
          status: "ok",
          data: { title: (input as { text: string }).text, spans: [], ambiguities: [] },
        }),
      ),
    );
  const reader = new CaptureReader(profile, () => TODAY);
  const first = reader.read("Call Ann");
  const second = reader.read("Call Anna");
  await flush();
  gates[1]!();
  gates[0]!();
  expect(await first).toBeNull();
  expect((await second)?.ok).toBe(true);

  host.parse = async () => ({ status: "ok", data: { title: 3 } });
  expect(
    await parseCapture(profile, {
      text: "x",
      today: TODAY,
      now: "1",
      context: { area: null, project: null, page: null, selection: null },
    }),
  ).toEqual({ ok: false, error: "unavailable" });
  host.parse = async () => ({ status: "error", error: "tasks_off" });
  expect((await reader.read("x"))?.ok).toBe(false);
});

test("today's counts come from native's changes and ignore what is not a count", async () => {
  const counts = new TodayCounts(profile);
  await counts.start();
  expect(counts.value).toBeNull();
  system(["tasks"], { today: { today: 2, overdue: 1 } });
  expect(counts.value).toEqual({ today: 2, overdue: 1 });
  system(["tasks"], { today: { today: -1, overdue: 1 } });
  system(["tasks"], { today: null });
  system(["inbox"], { today: { today: 9, overdue: 9 } });
  expect(counts.value).toEqual({ today: 2, overdue: 1 });
  counts.dispose();
});

test("the current tool's session files tasks by area, completes through Rust and reopens honestly", async () => {
  const session = new TaskSession(profile);
  session.setView("all", TODAY);
  await session.start();
  // No area shown: a new task waits in the Inbox.
  const loose = await session.create({ title: "Sort the receipts" });
  expect(server.records.get(loose!)!.draft.content).toMatchObject({ status: "inbox", area: null });
  // A list is a project, and needs an area to live in.
  expect(await session.saveList("Errands")).toBeNull();
  expect(session.failure).toBe("needs_area");
  await session.discard();

  session.defaultArea = "area-1";
  const list = await session.saveList("Errands");
  expect(list).toMatchObject({ area: "area-1", title: "Errands" });
  const filed = await session.create({ title: "Buy stamps", list: list!.id });
  expect(server.records.get(filed!)!.draft.content).toMatchObject({
    status: "ready",
    area: "area-1",
    project: list!.id,
  });

  expect(await session.setStatus(filed!, "done")).toBe(true);
  expect(
    calls.some((call) => call.kind === "mutate" && call.command.intent.kind === "complete_task"),
  ).toBe(true);
  expect(server.records.get(filed!)!.draft.content).toMatchObject({
    status: "done",
    completed: true,
  });

  // Reopening a task with no home returns it to the Inbox, never to Ready.
  await session.setStatus(loose!, "done");
  expect(await session.setStatus(loose!, "ready")).toBe(true);
  expect(server.records.get(loose!)!.draft.content).toMatchObject({ status: "inbox" });

  // Filing a loose task in the list moves it to the list's area as Ready.
  expect(await session.organize(loose!, list!.id)).toBe(true);
  expect(server.records.get(loose!)!.draft.content).toMatchObject({
    status: "ready",
    area: "area-1",
    project: list!.id,
  });
  session.stop();
});

test("the current tool's session reads Rust's sections as one list and hears agents' changes", async () => {
  server.records.set("a", taskRecord("a", "Overdue", { due_date: "2026-11-01" }));
  server.records.set("b", taskRecord("b", "Today", { due_date: TODAY }));
  const session = new TaskSession(profile);
  session.setView("today", TODAY);
  await session.start();
  expect(session.rows.map((row) => row.id)).toEqual(["a", "b"]);
  server.records.set("c", taskRecord("c", "Made by an agent", { due_date: TODAY }));
  vi.useFakeTimers();
  system(["tasks"]);
  await vi.advanceTimersByTimeAsync(200);
  expect(session.rows.map((row) => row.id)).toEqual(["a", "b", "c"]);
  session.stop();
});

test("projects are read from Rust's overview, and a reply overtaken by a change is dropped", async () => {
  server.projects.set("p", {
    id: "p",
    revision: "1",
    trashed: false,
    created_at: "1",
    updated_at: "1",
    area: "area-1",
    title: "Move house",
    goal: "",
    state: "active",
    start: null,
    target: null,
    sort_key: null,
  });
  server.records.set("a", taskRecord("a", "Pack", { project: "p" }));
  server.records.set("b", taskRecord("b", "Book a van", { project: "p", status: "done" }));
  server.records.set("c", taskRecord("c", "Skip", { project: "p", status: "cancelled" }));
  const session = new ProjectsSession(profile, () => TODAY);
  await session.start();
  const summary = session.find("p")!;
  expect(summary).toMatchObject({ open: 1, done: 1 });
  expect(progress(summary)).toBe(0.5);
  expect(session.inArea("area-1").map((one) => one.project.id)).toEqual(["p"]);
  expect(session.inArea("area-2")).toEqual([]);

  const late = held();
  host.resource = async (owner, call) => {
    await late.gate;
    return server.call(owner, call);
  };
  const stale = session.refresh();
  host.resource = (owner, call) => server.call(owner, call);
  server.projects.get("p")!.trashed = true;
  system(["projects"]);
  await flush();
  await flush();
  expect(session.inArea("area-1")).toEqual([]);
  late.release();
  await stale;
  expect(session.inArea("area-1")).toEqual([]);
  session.dispose();
});
