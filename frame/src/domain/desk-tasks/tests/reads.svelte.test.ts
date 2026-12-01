import { afterEach, expect, it, vi } from "vitest";
import type {
  WorkEnvironmentSnapshot,
  ResourceRecord_Serialize as ResourceRecord,
} from "$shared/ipc/bindings";
import { commands } from "$shared/ipc/bindings";
import { environmentSession } from "$domain/work-environment";
import { deskTasks } from "../index";
import * as reader from "../read";
import { events } from "$shared/ipc/native-events";

const scope = { profile: "p", space: "s", desk: "metered" };
function snapshot(n: number): WorkEnvironmentSnapshot {
  return {
    version: 1,
    profile: scope.profile,
    space: scope.space,
    id: scope.desk,
    title: "Desk",
    lifecycle: "active",
    revision: "1",
    elements: Array.from({ length: n }, (_, i) => ({
      id: "e" + i,
      area: "a" + i,
      reference: { kind: "objective", objective: "w" + i },
    })),
    areas: Array.from({ length: n }, (_, i) => ({
      id: "a" + i,
      task: "t" + i,
      title: "Area " + i,
    })),
    view: { revision: "1", x: 0, y: 0, zoom_milli: 1000, placements: [] },
  };
}
afterEach(() => {
  deskTasks.stop();
  vi.useRealTimers();
});

it("reads 64 linked tasks once, batches three scoped objectives every 900 ms, and settles idle", async () => {
  vi.useFakeTimers();
  const env = environmentSession(scope.profile, scope.space, scope.desk)!;
  env.snapshot = snapshot(64);
  const release = vi.fn();
  vi.spyOn(env, "observeDesk").mockImplementation((read) => {
    read(env.snapshot!);
    return release;
  });
  const workEvent = vi.spyOn(events.workChanged, "listen").mockResolvedValue(vi.fn());
  vi.spyOn(events.workHumanChanged, "listen").mockResolvedValue(vi.fn());
  vi.spyOn(events.resourceChanged, "listen").mockResolvedValue(vi.fn());
  const record = vi.spyOn(commands, "resourceCall").mockImplementation(async (profile, call) => {
    if (call.kind !== "get") throw new Error("unexpected task mutation");
    const item = {
      id: call.id,
      revision: "1",
      updated_at: "1",
      trashed: false,
      draft: { title: call.id, content: { kind: "task", status: "open" } },
    } as ResourceRecord;
    return { profile, response: { kind: "record", record: item } };
  });
  const run = vi.spyOn(reader, "readRun").mockImplementation(async (_profile, objective) => ({
    objective,
    revision: "1",
    started: 0,
    at: 0,
    ask: null,
    completed: null,
    execution: undefined,
    request: "",
    title: "",
    firstTitle: "",
    frame: null,
    picture: null,
    state: "todo",
    line: "",
  }));
  deskTasks.follow(scope);
  await vi.advanceTimersByTimeAsync(0);
  expect(record).toHaveBeenCalledTimes(64);
  expect(deskTasks.rows).toHaveLength(64);
  expect(run).toHaveBeenCalledTimes(3);
  await vi.advanceTimersByTimeAsync(899);
  expect(run).toHaveBeenCalledTimes(3);
  await vi.advanceTimersByTimeAsync(1);
  expect(run).toHaveBeenCalledTimes(6);
  await vi.runAllTimersAsync();
  expect(run).toHaveBeenCalledTimes(64);
  expect(vi.getTimerCount()).toBe(0);
  const notify = workEvent.mock.calls[0]![0];
  notify({ payload: { profile: "other", work: "w0" } } as Parameters<typeof notify>[0]);
  notify({ payload: { profile: "p", work: "elsewhere" } } as Parameters<typeof notify>[0]);
  expect(vi.getTimerCount()).toBe(0);
  for (let i = 0; i < 8; i++)
    notify({ payload: { profile: "p", work: "w0" } } as Parameters<typeof notify>[0]);
  await vi.advanceTimersByTimeAsync(900);
  expect(run).toHaveBeenCalledTimes(65);
  expect(record).toHaveBeenCalledTimes(64);
  expect(vi.getTimerCount()).toBe(0);
  deskTasks.stop();
  expect(release).toHaveBeenCalledOnce();
  env.snapshot = null;
});

it("auto-names only the first request, persists seen, and changes personal status only on intent", async () => {
  vi.useFakeTimers();
  const clock = Date.now();
  const storage = new Map<string, string>([
    ["zephium.desk.seen.p.metered", JSON.stringify({ baseline: clock - 2000, areas: {} })],
  ]);
  vi.stubGlobal("localStorage", {
    getItem: (k: string) => storage.get(k) ?? null,
    setItem: (k: string, v: string) => storage.set(k, v),
  });
  const env = environmentSession(scope.profile, scope.space, scope.desk)!;
  env.snapshot = snapshot(2);
  vi.spyOn(env, "observeDesk").mockImplementation((read) => {
    read(env.snapshot!);
    return () => {};
  });
  vi.spyOn(events.workChanged, "listen").mockResolvedValue(() => {});
  vi.spyOn(events.workHumanChanged, "listen").mockResolvedValue(() => {});
  vi.spyOn(events.resourceChanged, "listen").mockResolvedValue(() => {});
  const edit = vi.spyOn(env, "edit").mockImplementation(async (change) => {
    const current = env.snapshot!;
    if (change.kind === "rename_area")
      current.areas.find((a) => a.id === change.area)!.title = change.title;
    if (change.kind === "remove")
      current.elements = current.elements.filter((e) => e.id !== change.element);
    if (change.kind === "remove_area")
      current.areas = current.areas.filter((a) => a.id !== change.area);
    env.snapshot = { ...current, revision: String(Number(current.revision) + 1) };
    return true;
  });
  const tasks = new Map<string, ResourceRecord>();
  for (const [id, title] of [
    ["t0", "First request"],
    ["t1", "My title"],
  ] as const) {
    tasks.set(id, {
      id,
      revision: "1",
      updated_at: String(Math.floor(clock / 1000)),
      trashed: false,
      draft: { title, content: { kind: "task", status: "open", details: { completed_at: null } } },
    } as ResourceRecord);
  }
  const calls = vi.spyOn(commands, "resourceCall").mockImplementation(async (profile, call) => {
    if (call.kind === "get")
      return {
        profile,
        response: { kind: "record", record: structuredClone(tasks.get(call.id)!) },
      };
    if (call.kind === "acknowledge") return { profile, response: { kind: "acknowledged" } };
    if (call.kind !== "mutate" || call.command.intent.kind !== "update_task")
      throw new Error("unexpected write");
    const intent = call.command.intent;
    const record = structuredClone(tasks.get(intent.id)!);
    for (const field of intent.set) {
      if (field.field === "title") record.draft.title = field.value;
      if (field.field === "status" && record.draft.content.kind === "task") {
        record.draft.content.status = field.value;
        record.draft.content.details.completed_at =
          field.value === "done" ? String(Math.floor(clock / 1000)) : null;
      }
    }
    record.revision = String(Number(record.revision) + 1);
    tasks.set(record.id, record);
    return {
      profile,
      response: {
        kind: "applied",
        request_id: call.command.request_id,
        applied_revision: record.revision,
        record,
      },
    };
  });
  vi.spyOn(reader, "readRun").mockImplementation(async (_profile, objective) => ({
    objective,
    revision: "1",
    started: clock - 2000,
    at: clock - 1,
    completed: clock - 1,
    execution: "run",
    ask: null,
    request: "First request",
    title: "Result",
    firstTitle: "Result",
    frame: null,
    picture: null,
    state: "todo",
    line: "Result",
  }));
  deskTasks.follow(scope);
  await vi.runAllTimersAsync();
  expect(deskTasks.rows.map((r) => r.title)).toEqual(["Result", "My title"]);
  expect(edit.mock.calls.map((c) => c[0])).toEqual([
    { kind: "rename_area", area: "a0", title: "Result" },
  ]);
  const writes = calls.mock.calls.flatMap(([, c]) =>
    c.kind === "mutate" ? [c.command.intent] : [],
  );
  expect(writes).toEqual([
    {
      kind: "update_task",
      id: "t0",
      set: [{ field: "title", value: "Result" }],
      expect: [{ field: "title", value: "First request" }],
    },
  ]);
  expect(deskTasks.rows.every((r) => r.finished && r.state === "todo")).toBe(true);
  const visits = vi
    .spyOn(commands, "controlDeskVisits")
    .mockResolvedValue({ status: "ok", data: null });
  deskTasks.seen("a0");
  expect(visits).toHaveBeenCalledWith(scope.profile, {
    desk: scope.desk,
    baseline: clock - 2000,
    areas: [["a0", Date.now()]],
  });
  expect(deskTasks.rows.find((r) => r.area === "a0")?.finished).toBe(false);
  deskTasks.stop();
  deskTasks.follow(scope);
  await vi.runAllTimersAsync();
  expect(deskTasks.rows.find((r) => r.area === "a0")?.finished).toBe(false);
  expect(deskTasks.rows.find((r) => r.area === "a1")?.finished).toBe(true);
  expect(await deskTasks.waiting("a1", true)).toBe(true);
  expect(deskTasks.rows[0]?.state).toBe("waiting");
  expect(await deskTasks.waiting("a1", false)).toBe(true);
  expect(await deskTasks.complete("a0", true)).toBe(true);
  expect(await deskTasks.putAwayDone()).toBe(true);
  expect(edit.mock.calls.slice(-2).map((c) => c[0])).toEqual([
    { kind: "remove", element: "e0" },
    { kind: "remove_area", area: "a0" },
  ]);
  expect(tasks.get("t0")?.draft.content.status).toBe("done");
  expect(deskTasks.rows.map((r) => r.area)).toEqual(["a1"]);
  env.snapshot = null;
});
