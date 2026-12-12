import { expect, test, vi } from "vitest";

const mocks = vi.hoisted(() => ({
  settle: vi.fn(),
  create: vi.fn(),
}));
vi.mock("$domain/operations", () => ({
  settle: mocks.settle,
  operations: { waitForDisposition: vi.fn(), onDisposition: vi.fn(() => () => {}) },
}));
vi.mock("$shared/ipc/bindings", () => ({ commands: { profilesCreate: mocks.create } }));
vi.mock("$shared/ipc/native-events", () => ({ events: {} }));
vi.mock("$shared/lib/drafts", () => ({ forgetDrafts: vi.fn() }));

import { create } from "../profiles.svelte";

const draft = { style: "initials" as const, color: 1, symbol: 0, photo: null };

test("a create whose switch waits for the browser return still made the profile", async () => {
  mocks.settle.mockResolvedValue({
    outcome: "deferred",
    disposition: {
      operation_id: "0000000000000001",
      outcome: "deferred",
      reason: "native_work_pending",
    },
  });
  await expect(create("Work", draft, true)).resolves.toBe(true);
  expect(mocks.create).toHaveBeenCalledWith("Work", draft, true);
});

test("a refused create is not reported as made", async () => {
  mocks.settle.mockResolvedValue({ outcome: "rejected", disposition: null });
  await expect(create("Work", draft)).resolves.toBe(false);
});
