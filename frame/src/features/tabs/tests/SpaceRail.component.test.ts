import { afterEach, expect, test, vi } from "vitest";
import { page, userEvent } from "vitest/browser";
import { render } from "vitest-browser-svelte";
import "$styles/global.css";
import { emitNativeEvent } from "$shared/testing/native-events";
import { revision, spaceFixture, tabFixture } from "$shared/testing/fixtures";
import { preferences } from "$domain/preferences";
import { profiles } from "$domain/profiles";
import { tabs } from "$domain/tabs";
import { uiCommands } from "$domain/ui-commands";
import { surface } from "$domain/surface";
import * as sidebar from "$session/sidebar-mode.svelte";
import TabRail from "../components/TabRail.svelte";
import * as requests from "../lib/space-requests.svelte";

const switched = vi.hoisted((): string[] => []);
const openTab = vi.hoisted(() => vi.fn());
const stepped = vi.hoisted(() => vi.fn());
const current = vi.hoisted(() => ({ id: "p" }));

const roster = () => ({
  current: current.id,
  private: false,
  private_tabs: null,
  profiles: [
    { id: "p", name: "Personal", kind: "default" as const },
    { id: "w", name: "Work", kind: "named" as const },
  ].map((profile) => ({
    ...profile,
    avatar: { style: "initials" as const, color: 1, symbol: 0, revision: 1 },
  })),
});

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
    spacesStep: stepped.mockImplementation(ok),
    profilesGet: async () => ({ status: "ok" as const, data: roster() }),
    searchShortcutDefaults: async () => [],
    spacesSwitch: async (id: string) => {
      switched.push(id);
      return { accepted: true, operation_id: null };
    },
    keymapEntries: async () => [],
  });
});

afterEach(() => {
  openTab.mockClear();
  stepped.mockClear();
  current.id = "p";
  preferences.dispose();
  switched.length = 0;
  sidebar.setMode("default");
  tabs.dispose();
  uiCommands.dispose();
  surface.dispose();
  requests.take();
});

let projection = 7;

async function rail(active = "home") {
  await page.viewport(420, 700);
  await tabs.init();
  await uiCommands.init();
  const open = [tabFixture({ id: "a", title: "Alpha" })];
  emitNativeEvent("itemsChanged", {
    projection_revision: revision(projection++),
    profile: { id: "p", name: "Personal", kind: "default" },
    spaces: [spaceFixture("home", "Home"), spaceFixture("studio", "Studio")],
    active_space_id: active,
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
  await screen.getByRole("button", { name: "Spaces — Home" }).click();
  expect(sidebar.isCompact()).toBe(true);
  expect(requests.pending()).toBeNull();
  await screen.getByRole("menuitem", { name: "Studio" }).click();
  expect(switched).toEqual(["studio"]);
  expect(sidebar.isCompact()).toBe(true);
});

test("New Space and Edit from the stack open the column in place", async () => {
  const screen = await rail();
  await screen.getByRole("button", { name: "Spaces — Home" }).click();
  await screen.getByRole("menuitem", { name: "New Space" }).click();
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

test("New Space from the menu bar asks for it in the column, not in a panel beside the rail", async () => {
  await rail();
  emitNativeEvent("uiCommand", "space.new");
  await vi.waitFor(() => expect(requests.pending()?.kind).toBe("new"));
  expect(sidebar.isCompact()).toBe(false);
});

async function spacesAcrossProfiles(on: boolean) {
  await preferences.init();
  emitNativeEvent("uiCommand", `preference.tabs.spaces-across-profiles=${on}`);
  if (on) await expect.poll(() => profiles.current()?.id).toBe(current.id);
}

const swipe = (target: HTMLElement, deltaX: number, count = 6) => {
  for (let index = 0; index < count; index += 1) {
    const wheel = new WheelEvent("wheel", { deltaX, bubbles: true });
    Object.defineProperty(wheel, "webkitDirectionInvertedFromDevice", { value: true });
    target.dispatchEvent(wheel);
  }
};

const sheetOf = (screen: { container: HTMLElement }) =>
  screen.container.querySelector<HTMLElement>(".rail-sheet")!;

const settle = async (screen: { container: HTMLElement }) => {
  await expect.poll(() => sheetOf(screen).style.transform, { timeout: 2000 }).toBe("");
  // Past the swipe's own cool-down, so the next one is read afresh.
  await new Promise((resolve) => setTimeout(resolve, 200));
};

test("past the rail's last space a swipe goes nowhere unless every profile's spaces are one row", async () => {
  const screen = await rail("studio");
  const list = screen.container.querySelector<HTMLElement>(".rail-list")!;

  swipe(list, 30);
  expect(stepped).not.toHaveBeenCalled();
  await settle(screen);

  await spacesAcrossProfiles(true);
  swipe(list, 30);
  expect(stepped).toHaveBeenCalledExactlyOnceWith(1);
});

test("the rail's row of profiles has ends: no step before the first or past the last", async () => {
  const screen = await rail();
  await spacesAcrossProfiles(true);
  const list = screen.container.querySelector<HTMLElement>(".rail-list")!;

  // Personal is the first profile and Home its first space.
  swipe(list, -30);
  expect(stepped).not.toHaveBeenCalled();
  await settle(screen);

  // Work is the last profile; on its last space a step forward goes nowhere.
  current.id = "w";
  emitNativeEvent("profilesChanged", roster());
  emitNativeEvent("itemsChanged", {
    projection_revision: revision(projection++),
    profile: { id: "w", name: "Work", kind: "named" },
    spaces: [spaceFixture("home", "Home"), spaceFixture("studio", "Studio")],
    active_space_id: "studio",
    nodes: [{ id: "a", parent_id: null, section: "today", kind: { type: "tab", tab_id: "a" } }],
    tabs: [tabFixture({ id: "a", title: "Alpha" })],
    active: "a",
    split_group: null,
  });
  await expect.poll(() => profiles.current()?.id).toBe("w");
  await settle(screen);
  swipe(list, 30);
  expect(stepped).not.toHaveBeenCalled();
});

test("a rail step into another profile's space is carried home as it lands", async () => {
  const screen = await rail("studio");
  await spacesAcrossProfiles(true);
  const list = screen.container.querySelector<HTMLElement>(".rail-list")!;
  const sheet = sheetOf(screen);

  swipe(list, 30);
  expect(stepped).toHaveBeenCalledExactlyOnceWith(1);
  await expect.poll(() => sheet.style.transform, { timeout: 2000 }).not.toBe("");

  emitNativeEvent("itemsChanged", {
    projection_revision: revision(projection++),
    profile: { id: "w", name: "Work", kind: "named" },
    spaces: [spaceFixture("client", "Client", { tabs: 1 })],
    active_space_id: "client",
    nodes: [{ id: "a", parent_id: null, section: "today", kind: { type: "tab", tab_id: "a" } }],
    tabs: [tabFixture({ id: "a", title: "Alpha" })],
    active: "a",
    split_group: null,
  });
  // Not left waiting off to the side for a space of this profile's to arrive.
  await expect.poll(() => sheet.style.transform, { timeout: 2000 }).toBe("");
});
