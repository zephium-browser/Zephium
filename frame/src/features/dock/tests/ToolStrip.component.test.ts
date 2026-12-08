import "$styles/global.css";
import { afterEach, expect, test, vi } from "vitest";
import { render } from "vitest-browser-svelte";
import { page } from "vitest/browser";
import * as tools from "$session/tools.svelte";
import { preferences } from "$domain/preferences";
import { emitNativeEvent } from "$shared/testing/native-events";
import ToolStrip from "../components/ToolStrip.svelte";

const native = vi.hoisted(() => ({ waiting: 0 }));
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
vi.mock("$domain/inbox", () => ({
  InboxBadge: class {
    get value() {
      return { needs_you: native.waiting, results: 0, updates: 0, captures: 0 };
    }
    start = async () => {};
    dispose() {}
  },
}));
vi.mock("$domain/tabs", () => ({
  tabs: { profile: () => ({ id: "profile-a", name: "Personal", kind: "default" }) },
}));

afterEach(() => {
  tools.close();
  preferences.dispose();
  native.waiting = 0;
});

const labels = () =>
  [...document.querySelectorAll(".tool-strip button")].map((button) =>
    button.getAttribute("aria-label"),
  );

test("the toolbar holds Tasks, Automations, Notes, Time and Downloads, each opening in the sidebar's place", async () => {
  await preferences.init();
  await render(ToolStrip);
  expect(labels()).toEqual(["Tasks", "Automations", "Notes", "Time & Focus", "Downloads"]);
  for (const [label, kind] of [
    ["Tasks", "tasks"],
    ["Automations", "automations"],
    ["Notes", "notes"],
    ["Time & Focus", "time"],
    ["Downloads", "downloads"],
  ] as const) {
    const button = page.getByRole("button", { name: label, exact: true });
    await button.click();
    expect(tools.activeTool()).toBe(kind);
    await expect.element(button).toHaveAttribute("aria-pressed", "true");
  }
  await page.getByRole("button", { name: "Downloads", exact: true }).click();
  expect(tools.activeTool()).toBeNull();
});

test("what needs you is a count on Tasks, said in words, and Tasks stays lit over it", async () => {
  native.waiting = 2;
  await preferences.init();
  await render(ToolStrip);
  const tasks = page.getByRole("button", { name: "Tasks, 2 things need you" });
  await expect.element(tasks).toBeVisible();
  await expect.element(tasks).toHaveAttribute("data-tip", "Tasks, 2 things need you");
  expect(document.querySelector(".tool-strip .count")?.textContent).toBe("2");
  tools.open("inbox");
  await expect.element(tasks).toHaveAttribute("aria-pressed", "true");
  await tasks.click();
  expect(tools.activeTool()).toBeNull();
});

test("a feature switched off leaves the toolbar, and a private window keeps only what it may", async () => {
  await preferences.init();
  const screen = await render(ToolStrip);
  emitNativeEvent("uiCommand", "preference.notes.enabled=false");
  await expect.poll(labels).toEqual(["Tasks", "Automations", "Time & Focus", "Downloads"]);
  emitNativeEvent("uiCommand", "preference.notes.enabled=true");
  await screen.unmount();
  await render(ToolStrip, { system: false });
  expect(labels()).toEqual(["Notes", "Time & Focus", "Downloads"]);
});
