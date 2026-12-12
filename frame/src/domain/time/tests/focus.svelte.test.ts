import { beforeEach, expect, test, vi } from "vitest";

const host = vi.hoisted(() => ({
  focusListen: vi.fn(),
  commandListen: vi.fn(),
}));

vi.mock("$shared/ipc/bindings", async () => {
  const { mockBindings } = await import("$shared/testing/bindings");
  return mockBindings();
});
vi.mock("$shared/ipc/native-events", () => ({
  events: {
    focusChanged: { listen: host.focusListen },
    uiCommand: { listen: host.commandListen },
  },
}));

beforeEach(() => {
  vi.resetModules();
  host.focusListen.mockReset();
  host.commandListen.mockReset();
});

test("a failed startup registration releases the listener already installed", async () => {
  const stopFocus = vi.fn();
  host.focusListen.mockResolvedValue(stopFocus);
  host.commandListen.mockRejectedValue(new Error("registration failed"));
  const { init, dispose } = await import("../focus.svelte");

  await expect(init()).rejects.toThrow("registration failed");

  expect(stopFocus).toHaveBeenCalledOnce();
  dispose();
});
