import { beforeEach, expect, test, vi } from "vitest";
import type { ResourceCall_Deserialize } from "$shared/ipc/bindings";
import { resourceTestServer, taskRecord } from "$shared/testing/resources/server";

const host = vi.hoisted(() => ({
  resource: null as null | ((profile: string, call: ResourceCall_Deserialize) => Promise<unknown>),
  settle: vi.fn(),
}));
vi.mock("$shared/ipc/bindings", async () => {
  const { mockBindings } = await import("$shared/testing/bindings");
  return mockBindings({
    resourceCall: (profile, call) => host.resource!(profile, call) as never,
    areaCall: async () => ({ kind: "areas", items: [] }) as never,
  });
});
vi.mock("$shared/ipc/native-events", async () => {
  const { eventHub } = await import("$shared/testing/event-hub");
  return { events: eventHub("systemChanged", "resourceChanged").events };
});
vi.mock("$domain/operations", () => ({ settle: host.settle }));
vi.mock("$shared/lib/close", () => ({ registerCloseTask: () => () => {} }));

const { TasksModel } = await import("../lib/model.svelte");

const profile = "01J9ZQ3V6Q4M8Y2K7T5R1N0B3P";
let server: ReturnType<typeof resourceTestServer>;
let answer: ((call: ResourceCall_Deserialize) => unknown) | null;

beforeEach(() => {
  server = resourceTestServer(profile);
  answer = null;
  host.resource = async (owner, call) => answer?.(call) ?? server.call(owner, call);
  const day = new Date().toISOString().slice(0, 10);
  server.records.set("a", taskRecord("a", "Call Ada", { area: null, due_date: day }));
});

const mutating = (call: ResourceCall_Deserialize) => call.kind === "mutate";

async function started(place = {}) {
  const model = new TasksModel(profile, place);
  await model.start();
  return model;
}

test("a write native has not answered stays pending and never reads as done", async () => {
  const model = await started();
  const row = await vi.waitFor(() => model.row("a")!);
  // Admitted, and the ledger has not settled it in time.
  answer = (call) =>
    mutating(call) ? { profile, response: { kind: "deferred", operation: "op-1" } } : null;
  host.settle.mockResolvedValue({ outcome: "failed", reason: "timeout" });
  model.toggle(row);
  await vi.waitFor(() => expect(model.notice?.kind).toBe("pending"));
  expect(model.row("a")?.status).not.toBe("done");
  expect(server.records.get("a")!.draft.content).toMatchObject({ status: "inbox" });
  model.dispose();
});

test("a refusal says why and offers a retry only where trying again can help", async () => {
  const model = await started();
  const row = await vi.waitFor(() => model.row("a")!);
  answer = (call) =>
    mutating(call) ? { profile, response: { kind: "error", error: "unavailable" } } : null;
  model.toggle(row);
  await vi.waitFor(() => expect(model.notice?.kind).toBe("refused"));
  const notice = model.notice as Extract<typeof model.notice, { kind: "refused" }>;
  expect(notice.retry).toBeTypeOf("function");
  answer = (call) =>
    mutating(call) ? { profile, response: { kind: "error", error: "invalid" } } : null;
  model.priority(row, "high");
  await vi.waitFor(() => expect(model.notice).toMatchObject({ kind: "refused", retry: null }));
  model.dispose();
});

test("a landed completion can be undone, and the undo is written to native", async () => {
  const model = await started();
  const row = await vi.waitFor(() => model.row("a")!);
  model.toggle(row);
  await vi.waitFor(() => expect(model.notice?.kind).toBe("done"));
  expect(server.records.get("a")!.draft.content).toMatchObject({ status: "done" });
  const notice = model.notice as Extract<typeof model.notice, { kind: "done" }>;
  notice.undo!();
  await vi.waitFor(() =>
    expect(server.records.get("a")!.draft.content).toMatchObject({ status: "inbox" }),
  );
  model.dispose();
});

test("going somewhere keeps the place for the host and asks Rust for that view", async () => {
  const kept: unknown[] = [];
  const model = await started({ onplace: (place: unknown) => kept.push(place) });
  model.selection.set("a");
  model.go({ kind: "upcoming" });
  expect(kept).toEqual([{ kind: "upcoming" }]);
  expect(model.selection.active).toBeNull();
  model.go({ kind: "upcoming" });
  expect(kept).toHaveLength(1);
  model.layout = "board";
  model.go({ kind: "area", area: "area-1" });
  expect(model.layout).toBe("list");
  model.dispose();
});
