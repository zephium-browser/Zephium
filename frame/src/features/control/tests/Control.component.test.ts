import { afterEach, expect, test, vi } from "vitest";
import { render } from "vitest-browser-svelte";
import type { ControlSettingsV1 } from "$shared/ipc/bindings";
import { ControlSettings } from "../index";

const native = vi.hoisted(() => ({
  settings: vi.fn(),
  revoke: vi.fn(),
}));
vi.mock("$shared/ipc/bindings", async () => {
  const { mockBindings } = await import("$shared/testing/bindings");
  return mockBindings({
    controlCliStatus: async () => ({
      status: "ok",
      data: { installed: false, on_path: false, version: null, path: null, shell_setup: null },
    }),
    controlSettings: native.settings,
    controlRevoke: native.revoke,
  });
});

afterEach(() => vi.resetAllMocks());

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
