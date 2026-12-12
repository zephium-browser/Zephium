import { expect, test, vi } from "vitest";

const mocks = vi.hoisted(() => ({
  settle: vi.fn(),
  switch: vi.fn(),
}));
vi.mock("$domain/operations", () => ({
  settle: mocks.settle,
  operations: { waitForDisposition: vi.fn(), onDisposition: vi.fn(() => () => {}) },
}));
vi.mock("$shared/ipc/bindings", () => ({ commands: { profilesSwitch: mocks.switch } }));
vi.mock("$shared/ipc/native-events", () => ({ events: {} }));
vi.mock("$shared/lib/drafts", () => ({ forgetDrafts: vi.fn() }));

import { switchTo } from "../profiles.svelte";

const PROFILE = "01JABCDEFGHJKMNPQRSTVWXYZ0";

test("a switch queued for the browser's return is accepted, not failed", async () => {
  // Showing a browser page (Settings itself) queues the switch until the page
  // returns; native reports that as deferred, and the switch then happens.
  mocks.settle.mockResolvedValue({
    outcome: "deferred",
    disposition: {
      operation_id: "0000000000000001",
      outcome: "deferred",
      reason: "native_work_pending",
    },
  });
  await expect(switchTo(PROFILE)).resolves.toBe(true);
  expect(mocks.switch).toHaveBeenCalledWith(PROFILE);
});

test("a refused switch is not reported as accepted", async () => {
  mocks.settle.mockResolvedValue({ outcome: "rejected", disposition: null });
  await expect(switchTo(PROFILE)).resolves.toBe(false);
});
