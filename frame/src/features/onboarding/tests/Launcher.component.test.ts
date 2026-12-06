import { beforeEach, expect, test, vi } from "vitest";
import { render } from "vitest-browser-svelte";
import "$styles/global.css";
import { acceleratorKeys } from "$shared/lib/accelerator";
import { IS_MAC } from "$shared/platform";
import Launcher from "../components/steps/Launcher.svelte";

const native = vi.hoisted(() => ({
  location: "CmdOrCtrl+L" as string | null,
  ask: "CmdOrCtrl+E" as string | null,
  aiEnabled: true,
  registered: true,
}));
vi.mock("$domain/preferences", () => ({
  preferences: { commandOffered: () => native.aiEnabled },
}));
vi.mock("$shared/ipc/bindings", async () => {
  const { mockBindings } = await import("$shared/testing/bindings");
  return mockBindings({
    launcherTrigger: async () => ({
      shortcut: "CmdOrCtrl+Shift+Space",
      default_shortcut: "CmdOrCtrl+Shift+Space",
      registered: native.registered,
      editable: true,
      ownership_available: true,
      double_tap: "off",
      double_tap_supported: true,
      accessibility: false,
    }),
    keymapEntries: async () => [
      {
        id: "url.focus",
        title: "Open Location",
        group: "view",
        accelerator: native.location,
        default_accelerator: "CmdOrCtrl+L",
        customizable: true,
        customized: native.location !== "CmdOrCtrl+L",
      },
      {
        id: "tool.ai",
        title: "Ask Zephium",
        group: "window",
        accelerator: native.ask,
        default_accelerator: "CmdOrCtrl+E",
        customizable: true,
        customized: native.ask !== "CmdOrCtrl+E",
      },
    ],
  });
});

beforeEach(() => {
  native.location = "CmdOrCtrl+L";
  native.ask = "CmdOrCtrl+E";
  native.aiEnabled = true;
  native.registered = true;
});

test("shows the person's own Ask the page binding from the keymap", async () => {
  native.ask = IS_MAC ? "Cmd+F8" : "Ctrl+F8";
  const screen = await render(Launcher);
  await expect
    .element(screen.getByLabelText(acceleratorKeys(native.ask, IS_MAC).join(" "), { exact: true }))
    .toBeVisible();
  const askHint = screen.getByText("Ask Zephium about the page in front of you.");
  const locationHint = screen.getByText("For a page’s address in Zephium.");
  await expect.element(askHint).toBeVisible();
  await expect.element(locationHint).toBeVisible();
  expect(askHint.element().getBoundingClientRect().top).toBe(
    locationHint.element().getBoundingClientRect().top,
  );
});

test.each([
  { reason: "it has no binding", ask: null, aiEnabled: true },
  { reason: "AI is disabled", ask: "CmdOrCtrl+E", aiEnabled: false },
])("does not advertise Ask the page when $reason", async ({ ask, aiEnabled }) => {
  native.ask = ask;
  native.aiEnabled = aiEnabled;
  const screen = await render(Launcher);
  await expect.element(screen.getByText("For a page’s address in Zephium.")).toBeVisible();
  await expect
    .element(screen.getByText("Ask Zephium about the page in front of you."))
    .not.toBeInTheDocument();
});

test("distinguishes the global launcher shortcut from the current page-address shortcut", async () => {
  const screen = await render(Launcher);
  await expect.element(screen.getByText("Try it now, from any app.")).toBeVisible();
  await expect
    .element(
      screen.getByLabelText(acceleratorKeys("CmdOrCtrl+Shift+Space", IS_MAC).join(" "), {
        exact: true,
      }),
    )
    .toBeVisible();
  await expect.element(screen.getByText("For a page’s address in Zephium.")).toBeVisible();
  await expect
    .element(
      screen.getByLabelText(acceleratorKeys("CmdOrCtrl+L", IS_MAC).join(" "), { exact: true }),
    )
    .toBeVisible();
});

test("shows a remapped page shortcut even when the global shortcut is unavailable", async () => {
  native.location = "CmdOrCtrl+Alt+L";
  native.registered = false;
  const screen = await render(Launcher);
  await expect
    .element(
      screen.getByLabelText(acceleratorKeys(native.location, IS_MAC).join(" "), { exact: true }),
    )
    .toBeVisible();
  await expect.element(screen.getByText("Try it now, from any app.")).not.toBeInTheDocument();
});

test("does not advertise an unbound page shortcut", async () => {
  native.location = null;
  const screen = await render(Launcher);
  await expect.element(screen.getByText("Try it now, from any app.")).toBeVisible();
  await expect
    .element(screen.getByText("For a page’s address in Zephium."))
    .not.toBeInTheDocument();
});

test("highlights the pressed page-address keys in their displayed order", async () => {
  native.location = "CmdOrCtrl+Alt+L";
  const screen = await render(Launcher);
  const keys = screen.getByLabelText(acceleratorKeys(native.location, IS_MAC).join(" "), {
    exact: true,
  });
  await expect.element(keys).toBeVisible();
  window.dispatchEvent(
    new KeyboardEvent("keydown", {
      code: "KeyL",
      metaKey: IS_MAC,
      ctrlKey: !IS_MAC,
    }),
  );
  await expect.element(keys.getByText("L", { exact: true })).toHaveAttribute("data-down", "true");
  await expect
    .element(keys.getByText(IS_MAC ? "⌘" : "Ctrl", { exact: true }))
    .toHaveAttribute("data-down", "true");
  await expect
    .element(keys.getByText(IS_MAC ? "⌥" : "Alt", { exact: true }))
    .toHaveAttribute("data-down", "false");
  window.dispatchEvent(new KeyboardEvent("keyup", { code: "KeyL" }));
  await expect.element(keys.getByText("L", { exact: true })).toHaveAttribute("data-down", "false");
});
