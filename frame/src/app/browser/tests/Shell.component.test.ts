import "$styles/global.css";
import { afterEach, expect, test, vi } from "vitest";
import { render } from "vitest-browser-svelte";
import { page } from "vitest/browser";
import { flushSync } from "svelte";
import type { ItemsState, SidebarNodeView } from "$shared/ipc/bindings";
import { emitNativeEvent } from "$shared/testing/native-events";
import { tabFixture, revision, spaceFixture } from "$shared/testing/fixtures";
import { preferences } from "$domain/preferences";
import { tabs } from "$domain/tabs";
import { surface } from "$domain/surface";
import * as tools from "$session/tools.svelte";
import Shell from "../Shell.svelte";

const deskScope = { profile: "profile-a", space: "space-a" };
const native = vi.hoisted(() => ({
  activate: vi.fn(async (_id: string) => ({ accepted: true, operation_id: null })),
  waitForField: vi.fn<() => Promise<void>>().mockResolvedValue(undefined),
  commands: [] as string[],
}));

// The new tab is drawn here as on macOS; NewTabMaterial covers Windows' caption band.
vi.mock("$shared/platform", () => ({ IS_MAC: true, IS_WINDOWS: false }));
vi.mock("$features/search", async (original) => {
  const search = await original<typeof import("$features/search")>();
  return {
    ...search,
    loadNewTabSearch: async () => {
      await native.waitForField();
      return search.loadNewTabSearch();
    },
  };
});

vi.mock("$shared/ipc/bindings", async () => {
  const { mockBindings } = await import("$shared/testing/bindings");
  const { frameResource } = await import("$shared/testing/resources/server");
  return mockBindings({
    pagePermissionCardHost: async () => {},
    deskCall: async () => ({ kind: "listed", desks: [], next: null, selected: null, held: 0 }),
    homeSnapshot: async () => ({ ...deskScope, searches: [] }),
    blockerStats: async () => ({ status: "ok", data: { today: 0, last7Days: 0, days: [] } }),
    timeCall: async () => ({ kind: "focus_days", days: [] }),
    resourceCall: frameResource(async (profile) => ({
      profile,
      response: {
        kind: "task_overview",
        projects: [],
        counts: { inbox: 0, today: 0, overdue: 0, needs_you: 0, running: 0, upcoming: 0 },
      },
    })),
    settingGet: async () => null,
    searchShortcutDefaults: async () => [],
    runCommand: async (id) => {
      native.commands.push(id);
      emitNativeEvent("uiCommand", id);
      return { accepted: true, operation_id: null };
    },
    tabsBootstrap: async () => {},
    tabsActivate: native.activate,
    sidebarSetHidden: async () => {},
    sidebarSetWidth: async () => {},
  });
});
afterEach(() => {
  tools.close();
  preferences.dispose();
  surface.dispose();
  tabs.dispose();
  vi.clearAllMocks();
});

// Kept apps are one grid under the column since ef5769980; the row beside the profile is gone.
test("activating a kept app clears the sidebar selection before native activation", async () => {
  await page.viewport(900, 640);
  await surface.init();
  await tabs.init();
  const all = ["a", "b", "e1", "e2", "e3", "e4", "e5", "e6"].map((id) =>
    tabFixture({ id, title: `Tab ${id}` }),
  );
  const nodes: SidebarNodeView[] = all.map((tab) => ({
    id: tab.id,
    parent_id: null,
    section: tab.id.startsWith("e") ? "favorites" : "today",
    kind: { type: "tab", tab_id: tab.id },
  }));
  emitNativeEvent("itemsChanged", {
    projection_revision: revision(40),
    profile: null,
    spaces: [],
    active_space_id: null,
    nodes,
    tabs: all,
    active: "a",
    split_group: null,
  });
  const screen = await render(Shell);
  const selected = () => screen.container.querySelectorAll('[data-multi-selected="true"]');
  for (const index of [0, 5]) {
    screen.container
      .querySelector<HTMLButtonElement>('[data-zephium-tab-id="b"] .tab-open')!
      .dispatchEvent(new MouseEvent("click", { bubbles: true, shiftKey: true }));
    flushSync();
    expect(selected()).toHaveLength(2);
    let selectedAtActivation = -1;
    let barAtActivation = true;
    native.activate.mockImplementationOnce(async () => {
      flushSync();
      selectedAtActivation = selected().length;
      barAtActivation = screen.container.querySelector(".selection-bar") !== null;
      return { accepted: true, operation_id: null };
    });
    const tile = screen.container.querySelectorAll<HTMLButtonElement>(
      ".dock-stack .essential > button[data-plate]",
    )[index]!;
    expect(tile).not.toBeNull();
    tile.click();
    await expect
      .poll(() => native.activate.mock.calls.at(-1))
      .toEqual([tile.closest<HTMLElement>("[data-zephium-tab-id]")!.dataset.zephiumTabId]);
    expect(selectedAtActivation).toBe(0);
    expect(barAtActivation).toBe(false);
  }
});

test("Settings takes the whole column and returns to the same web tab", async () => {
  await surface.init();
  await tabs.init();
  const tab = tabFixture();
  const items = {
    projection_revision: revision(41),
    profile: null,
    spaces: [],
    active_space_id: null,
    nodes: [],
    tabs: [tab],
    active: tab.id,
    split_group: null,
  };
  emitNativeEvent("itemsChanged", items);
  const screen = await render(Shell);
  emitNativeEvent("uiCommand", "browser.settings");
  expect(screen.container.querySelector('[data-zephium-surface="settings"]')).not.toBeNull();
  expect(screen.container.querySelector(".settings-sidebar-navigation")).not.toBeNull();
  // Settings is the column's only content: the tab rows wait unseen for the return (918dd5f3d).
  const row = screen.container.querySelector<HTMLElement>(`[data-zephium-tab-id="${tab.id}"]`);
  expect(row?.checkVisibility()).toBe(false);
  expect(row?.closest("[inert]")).not.toBeNull();
  expect(screen.container.querySelector("aside")!.style.width).not.toBe("56px");
  emitNativeEvent("browserReturn", { ...items, projection_revision: revision(42) });
  expect(screen.container.querySelector('[data-zephium-surface="browse"]')).not.toBeNull();
  const tabRows = () => screen.container.querySelectorAll(`[data-zephium-tab-id="${tab.id}"]`);
  await expect.poll(() => tabRows().length).toBe(1);
  const rows = tabRows();
  expect(rows[0]?.querySelector("[data-zephium-tab-label]")?.textContent).toBe(tab.title);
  expect(screen.container.querySelector<HTMLInputElement>("[data-zephium-address]")?.value).toBe(
    "example.com",
  );
});

test("leaving Settings gives back the column the window had", async () => {
  await surface.init();
  await tabs.init();
  const tab = tabFixture();
  const items = {
    projection_revision: revision(44),
    profile: { id: "profile", name: "Personal", kind: "default" as const },
    spaces: [spaceFixture("space", "Home")],
    active_space_id: "space",
    nodes: [],
    tabs: [tab],
    active: tab.id,
    split_group: null,
  };
  emitNativeEvent("itemsChanged", items);
  const screen = await render(Shell);
  const column = screen.container.querySelector("aside")!;
  const expanded = column.style.width;
  const shown = () => ({
    width: column.style.width,
    resize: !!screen.container.querySelector('[aria-label="Resize sidebar"]'),
    toggle: !!screen.container.querySelector('[aria-label="Toggle sidebar"]'),
    modes: !!screen.container.querySelector('[aria-label="Switch between Browse and Work"]'),
  });
  const browse = { width: expanded, resize: true, toggle: true, modes: false };
  expect(shown()).toEqual(browse);

  emitNativeEvent("uiCommand", "browser.work");
  expect(surface.currentPage()).toBeNull();
  expect(shown()).toEqual(browse);

  emitNativeEvent("uiCommand", "browser.settings");
  await expect
    .poll(() => screen.container.querySelector(".settings-sidebar-navigation"))
    .not.toBeNull();
  emitNativeEvent("browserReturn", { ...items, projection_revision: revision(45) });
  await expect.poll(shown).toEqual(browse);
  expect(screen.container.querySelector(".settings-sidebar-navigation")).toBeNull();
});

// Tasks and Automations open as tools in the sidebar's place (rules.md §2, 918dd5f3d); the
// Tasks page native opens with `browser.tasks` still has no address row.
test("only a page in front has an address row: the Tasks page draws none, a tool keeps the page", async () => {
  await page.viewport(1200, 800);
  await surface.init();
  await tabs.init();
  const tab = tabFixture();
  const items = {
    projection_revision: revision(46),
    profile: { id: "profile", name: "Personal", kind: "default" as const },
    spaces: [spaceFixture("space", "Home")],
    active_space_id: "space",
    nodes: [
      { id: tab.id, parent_id: null, section: "today", kind: { type: "tab", tab_id: tab.id } },
    ],
    tabs: [tab],
    active: tab.id,
    split_group: null,
  } satisfies ItemsState;
  emitNativeEvent("itemsChanged", items);
  const screen = await render(Shell);
  const address = () =>
    screen.container.querySelector<HTMLInputElement>("aside [data-zephium-address]");
  const row = () => address()?.checkVisibility() ?? false;
  await expect.poll(row).toBe(true);

  emitNativeEvent("uiCommand", "browser.tasks");
  await expect.poll(() => surface.currentPage()).toBe("tasks");
  await expect.poll(row).toBe(false);
  // Still mounted: native reads the field behind the page.
  expect(address()).not.toBeNull();
  emitNativeEvent("browserReturn", { ...items, projection_revision: revision(47) });
  await expect.poll(() => surface.currentPage()).toBeNull();
  await expect.poll(row).toBe(true);

  for (const [view, tool] of [
    ["Tasks", "tasks"],
    ["Automations", "automations"],
  ] as const) {
    await screen.getByRole("button", { name: view, exact: true }).click();
    await expect.poll(() => tools.activeTool()).toBe(tool);
    expect(surface.currentPage()).toBeNull();
    const back = () => screen.container.querySelector<HTMLButtonElement>(".toolbar-back button");
    await expect.poll(() => back()?.checkVisibility()).toBe(true);
    expect(screen.container.querySelector("aside .side")).toBeNull();
    back()!.click();
    await expect.poll(() => tools.activeTool()).toBeNull();
    await expect.poll(row).toBe(true);
  }
});

async function mountDesk(projection: number) {
  await page.viewport(900, 640);
  await surface.init();
  await preferences.init();
  await tabs.init();
  const tab = tabFixture({
    id: "new-tab",
    url: null,
    home: true,
    projection_revision: revision(projection),
  });
  const items = {
    projection_revision: revision(projection),
    profile: { id: deskScope.profile, name: "Personal", kind: "default" },
    spaces: [spaceFixture(deskScope.space, "Home")],
    active_space_id: deskScope.space,
    nodes: [
      { id: tab.id, parent_id: null, section: "today", kind: { type: "tab", tab_id: tab.id } },
    ],
    tabs: [tab],
    active: tab.id,
    split_group: null,
    home: true,
  } satisfies ItemsState;
  emitNativeEvent("itemsChanged", items);
  const screen = await render(Shell);
  await expect.element(screen.getByRole("region", { name: "Desk", exact: true })).toBeVisible();
  return { screen, items };
}

// LazyView keeps a view loaded once, so this has to be the first test that mounts the desk's field.
test("the open Tools menu updates in place while the search field loads", async () => {
  let releaseField = () => {};
  const fieldLoad = new Promise<void>((resolve) => {
    releaseField = resolve;
  });
  native.waitForField.mockReturnValueOnce(fieldLoad);
  try {
    const { screen, items } = await mountDesk(51);
    const field = screen.getByRole("combobox", { name: "Search the web or enter an address" });
    await expect.element(field).not.toBeInTheDocument();

    const tools = screen.getByRole("button", { name: /^Tools — /u });
    await tools.click();
    const menu = screen.getByRole("menu", { name: /^Tools — /u });
    const settings = menu.getByRole("menuitem", { name: "Settings", exact: true });
    const profileItem = (name: string) =>
      menu.getByRole("menuitem", { name: `${name} — Profile Settings`, exact: true });
    await expect.element(profileItem("Personal")).toHaveFocus();
    const openMenu = menu.element();
    const settingsRow = settings.element();

    emitNativeEvent("itemsChanged", {
      ...items,
      projection_revision: revision(52),
      profile: { ...items.profile, name: "Renamed" },
    });
    await expect.element(profileItem("Renamed")).toHaveFocus();

    releaseField();
    await expect.element(field).toBeVisible();
    await expect.element(tools).toHaveAttribute("aria-expanded", "true");
    await expect.element(profileItem("Renamed")).toHaveFocus();
    expect(menu.element()).toBe(openMenu);
    expect(settings.element()).toBe(settingsRow);
    await settings.click();
    await expect.poll(() => surface.currentPage()).toBe("settings");
  } finally {
    releaseField();
  }
});

test("the Tools menu opens Settings and lets you switch from the last section to General", async () => {
  const { screen } = await mountDesk(50);
  emitNativeEvent("uiCommand", "settings.section.newtab");
  await screen.getByRole("button", { name: /^Tools — /u }).click();
  await screen.getByRole("menuitem", { name: "Settings", exact: true }).click();
  await expect.poll(() => surface.currentPage()).toBe("settings");
  // The section is called Desk since f1a6acf5e.
  await expect.element(screen.getByRole("heading", { name: "Desk", exact: true })).toBeVisible();
  await screen
    .getByRole("navigation", { name: "Settings", exact: true })
    .getByRole("button", { name: "General", exact: true })
    .click();
  await expect.element(screen.getByRole("heading", { name: "General", exact: true })).toBeVisible();
});

test("the desk row brings the desk back from Tasks", async () => {
  const { screen, items } = await mountDesk(90);
  emitNativeEvent("uiCommand", "browser.tasks");
  await expect.poll(() => surface.currentPage()).toBe("tasks");
  native.commands.length = 0;
  screen.container
    .querySelector<HTMLElement>(`aside [data-zephium-tab-id="new-tab"] .tab-open`)!
    .click();
  await expect.poll(() => native.commands).toContain("browser.return");
  emitNativeEvent("browserReturn", { ...items, projection_revision: revision(91) });
  await expect.poll(() => surface.currentPage()).toBeNull();
});
