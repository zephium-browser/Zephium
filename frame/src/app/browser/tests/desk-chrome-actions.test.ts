import { expect, test, vi } from "vitest";
import type {
  WorkEnvironmentSnapshot,
  WorkResponseV1_Serialize,
  commands,
} from "$shared/ipc/bindings";
import { placeBrowserTab, workAskIntent } from "../desk-chrome-actions";

const call = vi.hoisted(() => vi.fn<typeof commands.workCall>());
vi.mock("$shared/ipc/bindings", async () => {
  const { mockBindings } = await import("$shared/testing/bindings");
  return mockBindings({ workCall: call });
});

test("a task question accepts only a current offered option", () => {
  const step = {
    id: "step",
    status: "running" as const,
    kind: { kind: "ask" as const, prompt: "Choice?", options: ["First", "Second"], answer: null },
  };
  expect(workAskIntent(step, "run", "First")).toEqual({
    kind: "answer_step",
    execution: "run",
    step: "step",
    answer: "First",
  });
  expect(workAskIntent(step, "run", "Approve")).toBeNull();
  expect(workAskIntent({ ...step, status: "succeeded" }, "run", "First")).toBeNull();
  expect(
    workAskIntent({ ...step, kind: { ...step.kind, answer: "First" } }, "run", "Second"),
  ).toBeNull();
});

test("a local approval never accepts an arbitrary choice or a run-wide site grant", () => {
  const step = {
    id: "step",
    status: "running" as const,
    kind: { kind: "delete_file" as const, path: "/tmp/file" },
  };
  expect(workAskIntent(step, "run", "allow")).toEqual({
    kind: "approve_step",
    execution: "run",
    step: "step",
    approve: true,
  });
  expect(workAskIntent(step, "run", "deny")).toEqual({
    kind: "approve_step",
    execution: "run",
    step: "step",
    approve: false,
  });
  expect(workAskIntent(step, "run", "allow_run")).toBeNull();
  expect(workAskIntent(step, "run", "unknown")).toBeNull();
});

const who = { profile: "p", space: "s", desk: "d" };
const snapshot: WorkEnvironmentSnapshot = {
  version: 1,
  id: who.desk,
  profile: who.profile,
  space: who.space,
  title: "Desk",
  lifecycle: "active",
  revision: "2",
  areas: [{ id: "target", title: "Task" }],
  elements: [{ id: "element", reference: { kind: "browser", tab: "tab" }, area: null }],
  view: { revision: "1", x: 0, y: 0, zoom_milli: 1000, placements: [] },
};
const response = (reply: WorkResponseV1_Serialize["reply"]): WorkResponseV1_Serialize => ({
  version: 1,
  profile: who.profile,
  reply,
});

test("a drop on a stale or foreign task never sends a write", async () => {
  call.mockReset();
  call.mockResolvedValueOnce(
    response({
      kind: "environment",
      reply: { kind: "snapshot", snapshot: { ...snapshot, space: "other" } },
    }),
  );
  const place = placeBrowserTab(who, "target", "tab", () => true);
  await expect(place()).resolves.toBe(false);
  expect(call).toHaveBeenCalledExactlyOnceWith(who.profile, {
    kind: "environment",
    version: 1,
    request: { kind: "read_selected", id: who.desk },
  });
});

test("a dropped tab already on the desk is reassigned and uncertain delivery reuses the command", async () => {
  call.mockReset();
  call.mockResolvedValueOnce(
    response({ kind: "environment", reply: { kind: "snapshot", snapshot } }),
  );
  call.mockRejectedValueOnce(new Error("delivery unknown"));
  const place = placeBrowserTab(who, "target", "tab", () => true);
  await expect(place()).resolves.toBe(false);
  const envelope = call.mock.calls[1]?.[1];
  if (envelope?.kind !== "environment" || envelope.request.kind !== "command")
    throw new Error("Expected an environment command");
  expect(envelope.request.intent).toEqual({
    kind: "edit",
    id: who.desk,
    expected: "2",
    edit: { kind: "assign_area", element: "element", area: "target" },
  });
  call.mockResolvedValueOnce(
    response({
      kind: "environment",
      reply: {
        kind: "applied",
        command: envelope.request.command,
        applied_revision: "3",
        applied_view_revision: "1",
        replayed: true,
        snapshot: {
          ...snapshot,
          revision: "3",
          elements: [{ id: "element", reference: { kind: "browser", tab: "tab" }, area: "target" }],
        },
      },
    }),
  );
  await expect(place()).resolves.toBe(true);
  expect(call.mock.calls[2]).toEqual(call.mock.calls[1]);
});
