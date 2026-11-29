import { afterEach, expect, test, vi } from "vitest";
import { render } from "vitest-browser-svelte";
import type { ControlNeedsV1, ControlSettingsV1 } from "$shared/ipc/bindings";
import { ControlNeedsSession } from "$domain/control";
import { ControlNeeds, ControlSettings } from "../index";

const native = vi.hoisted(() => ({
  needs: vi.fn(),
  confirm: vi.fn(),
  pair: vi.fn(),
  settings: vi.fn(),
  revoke: vi.fn(),
}));
vi.mock("$shared/ipc/bindings", async () => {
  const { mockBindings } = await import("$shared/testing/bindings");
  return mockBindings({
    controlNeeds: native.needs,
    controlAnswerConfirm: native.confirm,
    controlAnswerPair: native.pair,
    controlCliStatus: async () => ({
      status: "ok",
      data: { installed: false, on_path: false, version: null, path: null, shell_setup: null },
    }),
    controlSettings: native.settings,
    controlRevoke: native.revoke,
  });
});

afterEach(() => vi.resetAllMocks());

test("Allow settles an act request exactly once and keeps the card until native removes it", async () => {
  const first: ControlNeedsV1 = {
    confirms: [
      {
        id: "one",
        client_label: "Command line",
        action_label: "Close tab",
        detail: "Inbox on example.test",
        danger: true,
        created_at: "2026-11-29T10:00:00Z",
      },
    ],
    pairs: [],
  };
  native.needs
    .mockResolvedValueOnce({ status: "ok", data: first })
    .mockResolvedValue({ status: "ok", data: { confirms: [], pairs: [] } });
  type Allowed = { status: "ok"; data: null };
  let settle!: (result: Allowed) => void;
  const decision = new Promise<Allowed>((resolve) => (settle = resolve));
  native.confirm.mockReturnValue(decision);
  const session = new ControlNeedsSession("profile");
  await session.start();
  try {
    const screen = await render(ControlNeeds, { session });
    await expect.element(screen.getByRole("heading", { name: "Close tab" })).toBeVisible();
    await screen.getByRole("button", { name: "Allow" }).click();
    await expect.element(screen.getByRole("button", { name: "Deny" })).toBeDisabled();
    expect(native.confirm.mock.calls).toEqual([["profile", "one", true]]);
    settle({ status: "ok", data: null });
    await expect
      .element(screen.getByRole("heading", { name: "Close tab" }))
      .not.toBeInTheDocument();
  } finally {
    session.dispose();
  }
});

test("pairing sends only the preset and selected options and permits retry after failure", async () => {
  const current: ControlNeedsV1 = {
    confirms: [],
    pairs: [
      {
        kind: "mcp",
        id: "pair",
        name: "Editor",
        parent_process: null,
        presets: ["read", "read_and_change"],
      },
    ],
  };
  native.needs.mockResolvedValue({ status: "ok", data: current });
  native.pair.mockResolvedValue({ status: "error", error: "unavailable" });
  const session = new ControlNeedsSession("profile");
  await session.start();
  try {
    const screen = await render(ControlNeeds, { session });
    await expect.element(screen.getByText("Allow “Editor” to use Zephium?")).toBeVisible();
    await screen.getByRole("checkbox", { name: "See tabs and read pages" }).click();
    await screen.getByRole("button", { name: "Read and change" }).click();
    expect(native.pair).toHaveBeenCalledWith("profile", "pair", {
      kind: "allow",
      preset: "read_and_change",
      browser_access: true,
      ask_start_stop: false,
    });
    await expect.element(screen.getByRole("alert")).toBeVisible();
    await screen.getByRole("button", { name: "Deny" }).click();
    expect(native.pair).toHaveBeenLastCalledWith("profile", "pair", { kind: "deny" });
  } finally {
    session.dispose();
  }
});

test("Settings shows scope, usage and recent actions and removes only a settled revocation", async () => {
  const snapshot: ControlSettingsV1 = {
    cli_command: "zephium",
    cli: { installed: false, version: "1.0.0", browser_access: false },
    clients: [
      {
        id: "editor",
        kind: "mcp",
        name: "Editor",
        scopes: ["tasks.read", "desk.read", "agents.lifecycle"],
        connected: true,
        last_used: null,
      },
    ],
    recent_actions: [
      {
        at: "1780000000000",
        client: "editor",
        class: "read",
        action: "tasks.list",
        outcome: "ok",
        ms: 0,
      },
    ],
  };
  native.settings.mockResolvedValue({ status: "ok", data: snapshot });
  native.revoke
    .mockResolvedValueOnce({ status: "error", error: "unavailable" })
    .mockResolvedValueOnce({ status: "ok", data: { ...snapshot, clients: [] } });
  const screen = await render(ControlSettings, { profile: "profile" });
  await expect
    .element(
      screen.getByText(
        "Reads tasks and the desk · Can ask to start or stop agents · Can’t see pages",
      ),
    )
    .toBeVisible();
  await expect.element(screen.getByText("tasks.list")).toBeVisible();
  expect(native.settings).toHaveBeenCalledTimes(1);
  const revoke = screen.getByRole("button", { name: "Revoke access for Editor" });
  await revoke.click();
  await expect.element(screen.getByRole("alert")).toBeVisible();
  await expect.element(revoke).toBeEnabled();
  await revoke.click();
  await expect.element(revoke).not.toBeInTheDocument();
  expect(native.revoke.mock.calls).toEqual([
    ["profile", "editor"],
    ["profile", "editor"],
  ]);
});
