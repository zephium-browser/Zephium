import "$styles/global.css";
import { expect, test, vi } from "vitest";
import { render } from "vitest-browser-svelte";
import { page } from "vitest/browser";
import { keymap } from "$domain/keymap";
import SearchRow from "../components/SearchRow.svelte";

const native = vi.hoisted(() => ({
  run: vi.fn(async () => ({ accepted: true, operation_id: null })),
}));
vi.mock("$shared/platform", () => ({ IS_MAC: true, IS_WINDOWS: false }));
vi.mock("$shared/ipc/bindings", async () => {
  const { mockBindings } = await import("$shared/testing/bindings");
  return mockBindings({
    runCommand: native.run,
    keymapEntries: async () => [
      {
        id: "launcher.toggle",
        title: "Toggle Launcher",
        group: "global",
        accelerator: "CmdOrCtrl+Shift+Space",
        default_accelerator: "CmdOrCtrl+Shift+Space",
        customizable: true,
        customized: false,
      },
    ],
  });
});

test("the search row reads as a field, says its key and opens the launcher", async () => {
  await keymap.init();
  await render(SearchRow);
  const row = page.getByRole("button", { name: "Search or enter an address" });
  await expect.element(row).toHaveTextContent(/^\s*Search\s*⇧⌘Space\s*$/);
  await expect.element(row).toHaveAttribute("aria-keyshortcuts", "⇧⌘Space");
  await row.click();
  expect(native.run).toHaveBeenCalledWith("launcher.toggle");
});
