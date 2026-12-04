import "$styles/global.css";
import { afterEach, expect, test, vi } from "vitest";
import { render } from "vitest-browser-svelte";
import { page } from "vitest/browser";
import * as tools from "$session/tools.svelte";
import { preferences } from "$domain/preferences";
import { emitNativeEvent } from "$shared/testing/native-events";
import ToolStrip from "../components/ToolStrip.svelte";

vi.mock("$shared/ipc/bindings", async () => {
  const { mockBindings } = await import("$shared/testing/bindings");
  return mockBindings({
    settingGet: async () => null,
    keymapEntries: async () => [],
    sidebarSetHidden: async () => {},
    sidebarPeek: async () => {},
    sidebarSetWidth: async () => {},
  });
});

afterEach(() => {
  tools.close();
  preferences.dispose();
});

const labels = () =>
  [...document.querySelectorAll(".tool-strip button")].map((button) =>
    button.getAttribute("aria-label"),
  );

test("the strip holds Tasks, Automations, Notes, Time and Downloads, each opening beside the column", async () => {
  await preferences.init();
  const automations = vi.fn();
  await render(ToolStrip, { automations });
  expect(labels()).toEqual(["Tasks", "Automations", "Notes", "Time & Focus", "Downloads"]);
  for (const [label, kind] of [
    ["Tasks", "tasks"],
    ["Notes", "notes"],
    ["Time & Focus", "time"],
    ["Downloads", "downloads"],
  ] as const) {
    const button = page.getByRole("button", { name: label, exact: true });
    await button.click();
    expect(tools.activeTool()).toBe(kind);
    await expect.element(button).toHaveAttribute("aria-pressed", "true");
  }
  await page.getByRole("button", { name: "Automations", exact: true }).click();
  expect(automations).toHaveBeenCalledOnce();
});

test("a feature switched off leaves the strip, and a private window keeps only what it may", async () => {
  await preferences.init();
  const screen = await render(ToolStrip, { automations: () => {} });
  emitNativeEvent("uiCommand", "preference.notes.enabled=false");
  await expect.poll(labels).toEqual(["Tasks", "Automations", "Time & Focus", "Downloads"]);
  emitNativeEvent("uiCommand", "preference.notes.enabled=true");
  await screen.unmount();
  await render(ToolStrip, { automations: () => {}, system: false });
  expect(labels()).toEqual(["Notes", "Time & Focus", "Downloads"]);
});
