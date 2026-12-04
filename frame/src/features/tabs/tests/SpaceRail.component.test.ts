import { afterEach, expect, test, vi } from "vitest";
import { page, userEvent } from "vitest/browser";
import { render } from "vitest-browser-svelte";
import "$styles/global.css";
import { emitNativeEvent } from "$shared/testing/native-events";
import { revision, spaceFixture, tabFixture } from "$shared/testing/fixtures";
import { tabs } from "$domain/tabs";
import { uiCommands } from "$domain/ui-commands";
import { surface } from "$domain/surface";
import * as sidebar from "$session/sidebar-mode.svelte";
import TabRail from "../components/TabRail.svelte";
import * as requests from "../lib/space-requests.svelte";

const switched = vi.hoisted((): string[] => []);
const openTab = vi.hoisted(() => vi.fn());

vi.mock("$shared/ipc/bindings", async () => {
  const { mockBindings } = await import("$shared/testing/bindings");
  const ok = async () => ({ accepted: true, operation_id: null });
  return mockBindings({
    tabsBootstrap: async () => {},
    tabsOpen: openTab.mockImplementation(ok),
    sidebarSetHidden: async () => {},
    sidebarPeek: async () => {},
    sidebarSetWidth: async () => {},
    settingSet: ok,
    settingGet: async () => null,
    spacesStep: ok,
    spacesSwitch: async (id: string) => {
      switched.push(id);
      return { accepted: true, operation_id: null };
    },
    keymapEntries: async () => [],
  });
});

afterEach(() => {
  openTab.mockClear();
  switched.length = 0;
  sidebar.setMode("default");
  tabs.dispose();
  uiCommands.dispose();
  surface.dispose();
  requests.take();
});

async function rail() {
  await page.viewport(420, 700);
  await tabs.init();
  await uiCommands.init();
  const open = [tabFixture({ id: "a", title: "Alpha" })];
  emitNativeEvent("itemsChanged", {
    projection_revision: revision(7),
    profile: { id: "p", name: "Personal", kind: "default" },
    spaces: [spaceFixture("home", "Home"), spaceFixture("studio", "Studio")],
    active_space_id: "home",
    nodes: [{ id: "a", parent_id: null, section: "today", kind: { type: "tab", tab_id: "a" } }],
    tabs: open,
    active: "a",
    split_group: null,
  });
  sidebar.setMode("compact");
  return render(TabRail, { entries: open, onSelect: () => {} });
}

test("the spaces button leads the rail and the new tab button follows the last tab", async () => {
  const screen = await rail();
  const buttons = [...screen.container.querySelectorAll<HTMLElement>(".rail-item")];
  expect(buttons[0]!.classList.contains("rail-spaces")).toBe(true);
  expect(buttons.at(-1)!.classList.contains("rail-new")).toBe(true);
  expect(screen.container.querySelectorAll(".rail-new")).toHaveLength(1);
  // The rail's list ends with the new-tab row, after the one tab.
  const rows = [...screen.container.querySelectorAll(".rail-list > li")];
  expect(rows.at(-1)!.querySelector(".rail-new")).not.toBeNull();
  expect(rows).toHaveLength(2);
});

test("middle-click opens a tab below the compact rail without activating its controls", async () => {
  const screen = await rail();
  screen.container.style.cssText = "display:flex;flex-direction:column;block-size:480px";
  const background = screen.container.querySelector<HTMLElement>(".rail-scroller")!;
  await userEvent.click(background, {
    button: "middle",
    position: { x: 24, y: background.clientHeight - 20 },
  });
  expect(openTab).toHaveBeenCalledOnce();
  await userEvent.click(screen.getByRole("button", { name: "New tab" }), { button: "middle" });
  expect(openTab).toHaveBeenCalledOnce();
});

test("the spaces button opens a stack beside the rail and switching happens there", async () => {
  const screen = await rail();
  expect(screen.container.querySelector(".rail-spaces .space-glyph")).toBeNull();
  await screen.getByRole("button", { name: "Spaces: Home" }).click();
  expect(sidebar.isCompact()).toBe(true);
  expect(requests.pending()).toBeNull();
  await screen.getByRole("menuitem", { name: "Studio" }).click();
  expect(switched).toEqual(["studio"]);
  expect(sidebar.isCompact()).toBe(true);
});

test("the stack offers Edit areas and New area opens the column in place", async () => {
  const screen = await rail();
  await screen.getByRole("button", { name: "Spaces: Home" }).click();
  await expect.element(screen.getByRole("menuitem", { name: "Edit spaces…" })).toBeVisible();
  await screen.getByRole("menuitem", { name: "New space…" }).click();
  expect(requests.pending()?.kind).toBe("new");
  expect(sidebar.isCompact()).toBe(false);
});

test("the full flow opens the column in place and hands the rail back when it is done", async () => {
  await rail();
  expect(sidebar.isCompact()).toBe(true);
  requests.openInColumn("list");
  expect(sidebar.isCompact()).toBe(false);
  const asked = requests.pending();
  expect(asked?.kind).toBe("list");
  // The flow dismissing is what releases the column.
  asked?.release?.();
  expect(sidebar.isCompact()).toBe(true);
});

test("New Area from the menu bar opens the column in place", async () => {
  await rail();
  emitNativeEvent("uiCommand", "space.new");
  await vi.waitFor(() => expect(requests.pending()?.kind).toBe("new"));
  expect(sidebar.isCompact()).toBe(false);
});
