import { afterEach, beforeEach, expect, test, vi } from "vitest";
import type { ControlSettingsV1 } from "$shared/ipc/bindings";
import { ControlNeedsSession, ControlSettingsSession } from "../index";

const native = vi.hoisted(() => ({
  settings: vi.fn(),
  revoke: vi.fn(),
  needs: vi.fn(),
  confirm: vi.fn(),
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
    controlNeeds: native.needs,
    controlAnswerConfirm: native.confirm,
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

test("Needs you changes are profile scoped and the settled source has no timer", async () => {
  native.needs.mockResolvedValue({ status: "ok", data: { confirms: [], pairs: [] } });
  const needs = new ControlNeedsSession("profile");
  await needs.start();
  const changed = (profile: string) =>
    window.dispatchEvent(new CustomEvent("zephium:control-needs-changed", { detail: profile }));

  changed("other");
  await vi.advanceTimersByTimeAsync(120_000);
  expect(native.needs).toHaveBeenCalledTimes(1);

  native.needs.mockResolvedValueOnce({
    status: "ok",
    data: {
      confirms: [
        {
          id: "confirm",
          client_label: "Command line",
          action_label: "Close tab",
          detail: "Inbox",
          danger: true,
          created_at: "2026-11-29T10:00:00Z",
        },
      ],
      pairs: [],
    },
  });
  changed("profile");
  await vi.advanceTimersByTimeAsync(0);
  expect(needs.count).toBe(1);
  expect(vi.getTimerCount()).toBe(0);
  needs.dispose();
  changed("profile");
  await vi.advanceTimersByTimeAsync(0);
  expect(native.needs).toHaveBeenCalledTimes(2);
});

test.each([
  { source: "reply", value: null },
  { source: "payload", value: { status: "ok", data: null } },
])("a null Needs you $source clears the snapshot and allows a later refresh", async ({ value }) => {
  const snapshot = { confirms: [], pairs: [] };
  const ok = { status: "ok", data: snapshot };
  native.needs.mockResolvedValueOnce(ok).mockResolvedValueOnce(value).mockResolvedValueOnce(ok);
  const owner = new ControlNeedsSession("profile");
  await owner.start();
  expect(owner.snapshot).toEqual(snapshot);

  await owner.refresh();
  expect(owner.snapshot).toBeNull();

  await owner.refresh();
  expect(owner.snapshot).toEqual(snapshot);
  expect(vi.getTimerCount()).toBe(0);
  owner.dispose();
});

test.each(["confirm", "proposal:folder"])(
  "a null %s answer settles as unavailable and preserves native refusals on retry",
  async (id) => {
    native.needs.mockResolvedValue({ status: "ok", data: { confirms: [], pairs: [] } });
    native.confirm
      .mockResolvedValueOnce(null)
      .mockResolvedValueOnce({ status: "error", error: "profile_closed" });
    const owner = new ControlNeedsSession("profile");
    expect(await owner.answerConfirm(id, true)).toBe("unavailable");
    expect(await owner.answerConfirm(id, true)).toBe("profile_closed");
    expect(native.confirm.mock.calls).toEqual([
      ["profile", id, true],
      ["profile", id, true],
    ]);
    await vi.advanceTimersByTimeAsync(0);
    expect(vi.getTimerCount()).toBe(0);
    owner.dispose();
  },
);

test("a handoff can wait for a person's folder selection without timing out", async () => {
  const { commands } = await import("$shared/ipc/bindings");
  let finish!: () => void;
  const pending = new Promise<{ status: "ok"; data: null }>((resolve) => {
    finish = () => resolve({ status: "ok", data: null });
  });
  native.confirm.mockReturnValueOnce(pending);
  native.needs.mockResolvedValue({ status: "ok", data: { confirms: [], pairs: [] } });
  const owner = new ControlNeedsSession("profile");
  const answer = owner.answerConfirm("proposal:folder", true);
  await vi.advanceTimersByTimeAsync(30000);
  expect(vi.getTimerCount()).toBe(0);
  expect(commands.controlAnswerConfirm).toHaveBeenCalledWith("profile", "proposal:folder", true);
  finish();
  expect(await answer).toBeNull();
  owner.dispose();
});
