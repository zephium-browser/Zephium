import { afterEach, beforeEach, expect, test, vi } from "vitest";
import type { ControlSettingsV1 } from "$shared/ipc/bindings";
import { ControlSettingsSession } from "../index";

const native = vi.hoisted(() => ({
  settings: vi.fn(),
  revoke: vi.fn(),
}));
vi.mock("$shared/ipc/bindings", async () => {
  const { mockBindings } = await import("$shared/testing/bindings");
  return mockBindings({
    controlSettings: native.settings,
    controlCliStatus: async () => ({
      status: "ok",
      data: { installed: false, on_path: false, version: null, path: null, shell_setup: null },
    }),
    controlRevoke: native.revoke,
  });
});

beforeEach(() => {
  vi.resetAllMocks();
  vi.useFakeTimers();
  vi.stubGlobal("window", new EventTarget());
});

afterEach(() => {
  vi.useRealTimers();
  vi.unstubAllGlobals();
});

const empty: ControlSettingsV1 = {
  cli_command: "zephium",
  cli: { installed: false, version: null, browser_access: false },
  browser: null,
  clients: [],
  recent_actions: [],
};

test("revoke waits for native settlement and keeps the row after a refusal", async () => {
  const initial = {
    ...empty,
    clients: [
      { id: "id", kind: "mcp", name: "Example", scopes: [], connected: true, last_used: null },
    ],
  };
  type Failure = { status: "error"; error: "unavailable" };
  let settle!: (result: Failure) => void;
  const pending = new Promise<Failure>((resolve) => (settle = resolve));
  native.settings.mockResolvedValue({ status: "ok", data: initial });
  native.revoke.mockReturnValueOnce(pending);
  const owner = new ControlSettingsSession("profile");
  await owner.start();

  const revoke = owner.revoke("id");
  expect(owner.busy).toBe("id");
  expect(owner.snapshot?.clients).toHaveLength(1);
  expect(await owner.revoke("id")).toBe(false);
  settle({ status: "error", error: "unavailable" });
  expect(await revoke).toBe(false);
  expect(owner.failed).toBe(true);
  expect(owner.snapshot?.clients).toHaveLength(1);

  native.revoke.mockResolvedValueOnce({ status: "ok", data: empty });
  expect(await owner.revoke("id")).toBe(true);
  expect(owner.failed).toBe(false);
  expect(owner.snapshot?.clients).toHaveLength(0);
  expect(native.revoke.mock.calls).toEqual([
    ["profile", "id"],
    ["profile", "id"],
  ]);
  expect(vi.getTimerCount()).toBe(0);
  owner.dispose();
});
