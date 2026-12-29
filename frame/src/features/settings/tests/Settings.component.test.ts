import { expect, test, vi } from "vitest";
import { render } from "vitest-browser-svelte";
import { flushSync, tick } from "svelte";
import * as m from "$shared/i18n/messages";
import * as settings from "../lib/settings-state.svelte";
import Settings from "../components/Settings.svelte";
import SettingsNavigation from "../components/SettingsNavigation.svelte";

const native = vi.hoisted(() => ({
  runCommand: vi.fn(async () => ({ accepted: true, operation_id: null })),
  select: vi.fn(),
}));
vi.mock("$shared/ipc/bindings", async () => {
  const { mockBindings } = await import("$shared/testing/bindings");
  return mockBindings({ runCommand: native.runCommand });
});
vi.mock("../lib/settings-state.svelte", async (importOriginal) => {
  const actual = await importOriginal<typeof import("../lib/settings-state.svelte")>();
  return { ...actual, select: native.select };
});

test("search results open Extensions or select their settings destination", async () => {
  settings.setQuery("extensions");
  const screen = await render(Settings);
  const extensions = screen.getByRole("button", { name: /Extensions/u });
  await expect.element(extensions).toBeVisible();
  expect(extensions.element().querySelector(".settings-result-section")?.textContent).toBe(
    m.settings_browser(),
  );

  await extensions.click();
  expect(native.runCommand).toHaveBeenCalledExactlyOnceWith("browser.extensions");
  expect(native.select).not.toHaveBeenCalled();

  native.runCommand.mockClear();
  settings.setQuery("archive");
  flushSync();
  const archive = screen.getByRole("button", { name: /Archive Today tabs/u });
  await archive.click();
  expect(native.select).toHaveBeenCalledExactlyOnceWith("tabs", "tabs.archive");
  expect(native.runCommand).not.toHaveBeenCalled();

  await screen.unmount();
  settings.setQuery("");
});

test("opening Settings focuses the current section", async () => {
  const panel = await render(Settings);
  await tick();
  expect(panel.getByRole("heading", { name: "General", level: 1 }).element()).toHaveFocus();
});

test("a late section leaves focus in the sidebar search", async () => {
  const sidebar = await render(SettingsNavigation);
  const search = sidebar.getByRole("searchbox", { name: "Search settings" });
  await search.click();
  const panel = await render(Settings);
  await tick();
  expect(panel.getByRole("heading", { name: "General", level: 1 }).element()).toBeVisible();
  expect(search.element()).toHaveFocus();
});
