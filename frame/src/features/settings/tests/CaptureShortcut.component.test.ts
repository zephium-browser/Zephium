import { afterEach, expect, test, vi } from "vitest";
import { render } from "vitest-browser-svelte";
import { userEvent } from "vitest/browser";
import "$styles/global.css";
import type { LauncherTrigger } from "$shared/ipc/bindings";
import LauncherShortcut from "../components/LauncherShortcut.svelte";

vi.mock("$shared/platform", () => ({ IS_MAC: true, IS_WINDOWS: false }));

const trigger = (capture: string | null, registered = true): LauncherTrigger => ({
  shortcut: "CmdOrCtrl+Shift+Space",
  default_shortcut: "CmdOrCtrl+Shift+Space",
  capture_shortcut: capture,
  capture_registered: registered,
  registered: true,
  editable: true,
  double_tap: "off",
  double_tap_supported: false,
  accessibility: false,
});
const native = vi.hoisted(() => ({
  state: vi.fn(),
  capture: vi.fn(),
  record: vi.fn(async (_active: boolean) => {}),
}));
vi.mock("$shared/ipc/bindings", async () => {
  const { mockBindings } = await import("$shared/testing/bindings");
  return mockBindings({
    launcherTrigger: native.state,
    captureSetShortcut: native.capture,
    launcherRecordShortcut: native.record,
  });
});
afterEach(() => vi.clearAllMocks());

test("the capture key starts unbound, records with the launcher's refusals, and can be removed", async () => {
  native.state.mockResolvedValue(trigger(null));
  native.capture
    .mockResolvedValueOnce({ type: "rejected", reason: "unavailable", trigger: trigger(null) })
    .mockResolvedValueOnce({ type: "applied", trigger: trigger("Alt+Shift+T") })
    .mockResolvedValueOnce({ type: "applied", trigger: trigger(null) });
  const screen = await render(LauncherShortcut);
  await expect.element(screen.getByText(/Not set/u)).toBeVisible();

  await screen.getByRole("button", { name: "Set the capture shortcut" }).click();
  expect(native.record).toHaveBeenLastCalledWith(true);
  await userEvent.keyboard("{Alt>}{Shift>}t{/Shift}{/Alt}");
  await expect
    .element(screen.getByText("Another app is already using this shortcut."))
    .toBeVisible();
  await userEvent.keyboard("{Alt>}{Shift>}t{/Shift}{/Alt}");
  await expect.element(screen.getByText("Opens the launcher straight in Task")).toBeVisible();
  expect(native.record).toHaveBeenLastCalledWith(false);

  await screen.getByRole("button", { name: "Remove" }).click();
  expect(native.capture).toHaveBeenLastCalledWith("");
  await expect.element(screen.getByText(/Not set/u)).toBeVisible();
});

test("a recorded key another app took is shown as not active", async () => {
  native.state.mockResolvedValue(trigger("Alt+Shift+T", false));
  const screen = await render(LauncherShortcut);
  await expect.element(screen.getByText(/another app may be using it/u)).toBeVisible();
});
