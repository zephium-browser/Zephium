import { afterEach, beforeEach, expect, test, vi } from "vitest";
import type { PagePermissionPromptEntryView } from "$shared/ipc/bindings";
import { emitNativeEvent } from "$shared/testing/native-events";
import { operations } from "$domain/operations";
import * as permissions from "../page-permissions.svelte";

const native = vi.hoisted(() => ({ respond: vi.fn(), status: vi.fn() }));
vi.mock("$shared/ipc/bindings", async () => {
  const { mockBindings } = await import("$shared/testing/bindings");
  return mockBindings({
    pagePermissionRespond: native.respond,
    operationsReconcile: async () => [],
    operationStatus: native.status,
  });
});

const request: PagePermissionPromptEntryView = {
  profile_id: "profile-a",
  item_id: "tab-a",
  request_id: "0000000000000001",
  origin: "https://media.example",
  kinds: ["camera"],
  rememberable: true,
  processing: false,
  in_sidebar: true,
  blocked_by_system: false,
};

let revision = 0;
function project(prompt: PagePermissionPromptEntryView | null) {
  emitNativeEvent("pagePermissionPromptChanged", {
    projection_revision: (++revision).toString(16).padStart(32, "0"),
    prompt,
  });
}

beforeEach(async () => {
  vi.useFakeTimers();
  vi.stubGlobal("window", new EventTarget());
  native.respond
    .mockReset()
    .mockResolvedValue({ accepted: true, operation_id: "0000000000000007" });
  native.status.mockReset().mockResolvedValue({ state: "pending" });
  await permissions.init();
  project(request);
});

afterEach(() => {
  permissions.dispose();
  operations.dispose();
  vi.useRealTimers();
});

test("closing the prompt during listener setup drops the unsent decision", async () => {
  permissions.respond(request, "allow_once");
  project(null);
  await vi.advanceTimersByTimeAsync(0);
  expect(native.respond).not.toHaveBeenCalled();
  expect(permissions.busy()).toBe(false);
  expect(permissions.failure()).toBeNull();
});

test("the shell can begin processing before a queued answer is sent", async () => {
  permissions.respond(request, "allow_once");
  project({ ...request, processing: true });
  await vi.advanceTimersByTimeAsync(0);
  expect(native.respond).not.toHaveBeenCalled();
  expect(permissions.busy()).toBe(true);
});

test("a late refusal cannot unlock a replacement request or show an error on it", async () => {
  native.respond.mockImplementationOnce(async () => {
    await new Promise((resolve) => setTimeout(resolve, 10));
    return { accepted: false, operation_id: null };
  });
  permissions.respond(request, "allow_once");
  await vi.advanceTimersByTimeAsync(0);
  const next = { ...request, request_id: "0000000000000002" };
  project(next);
  permissions.respond(next, "always_deny");
  await vi.advanceTimersByTimeAsync(10);
  expect(native.respond).toHaveBeenCalledTimes(2);
  expect(permissions.busy()).toBe(true);
  expect(permissions.failure()).toBeNull();
});

test("moving the same request to a sheet keeps its decision in flight", async () => {
  permissions.respond(request, "always_deny");
  const sheet = { ...request, in_sidebar: false };
  project(sheet);
  permissions.respond(sheet, "allow_once");
  await vi.advanceTimersByTimeAsync(0);
  expect(native.respond).toHaveBeenCalledExactlyOnceWith(
    request.profile_id,
    request.item_id,
    request.request_id,
    "always_deny",
  );
  expect(permissions.busy()).toBe(true);
});

test("an admission without an operation ID still lets the current request retry", async () => {
  native.respond.mockResolvedValueOnce({ accepted: true, operation_id: null });
  permissions.respond(request, "always_deny");
  await vi.advanceTimersByTimeAsync(0);
  expect(native.status).not.toHaveBeenCalled();
  expect(permissions.failure()).toBe("This request is no longer available.");
  expect(permissions.busy()).toBe(false);
  permissions.respond(request, "dismiss");
  await vi.advanceTimersByTimeAsync(0);
  expect(native.respond).toHaveBeenCalledTimes(2);
  expect(permissions.failure()).toBeNull();
});

test("disposing the prompt stops its disposition queries", async () => {
  permissions.respond(request, "always_deny");
  await vi.advanceTimersByTimeAsync(0);
  expect(native.status).toHaveBeenCalledOnce();
  permissions.dispose();
  await vi.advanceTimersByTimeAsync(30_000);
  expect(native.status).toHaveBeenCalledOnce();
  expect(permissions.failure()).toBeNull();
});
