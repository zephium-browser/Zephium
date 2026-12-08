import { afterEach, expect, test, vi } from "vitest";
import { page, userEvent } from "vitest/browser";
import { render } from "vitest-browser-svelte";
import "$styles/global.css";
import type { SidebarNodeView, TabView } from "$shared/ipc/bindings";
import { emitNativeEvent } from "$shared/testing/native-events";
import { revision, spaceFixture, tabFixture } from "$shared/testing/fixtures";
import { deskScene } from "$shared/testing/desk-scenes";
import { desks } from "$domain/desks";
import { tabs } from "$domain/tabs";
import { controlledTabs } from "$domain/control";
import { uiCommands } from "$domain/ui-commands";
import { IS_MAC } from "$shared/platform";
import SidebarBody from "../components/SidebarBody.svelte";
import { sidebarTree } from "../lib/sidebar-model";
import { deskFolds } from "../lib/desk-folds.svelte";

const nativeControl = vi.hoisted(() => ({ view: vi.fn(), takeOver: vi.fn() }));

vi.mock("$shared/ipc/bindings", async () => {
  const { mockBindings } = await import("$shared/testing/bindings");
  const ok = async () => ({ accepted: true, operation_id: null });
  return mockBindings({
    tabsBootstrap: async () => {},
    tabsOpen: ok,
    tabsActivate: ok,
    keymapEntries: async () => [],
    controlBrowserView: nativeControl.view,
    controlTakeOverTab: nativeControl.takeOver,
  });
});

let projection = 100;
const SEEDS = [
  { title: "Lisbon", ago: 0 },
  { title: "Kitchen", ago: 60_000 },
];

async function mount({
  system = true,
  incognito = false,
  active = "a1",
}: { system?: boolean; incognito?: boolean; active?: string } = {}) {
  const scene = deskScene(SEEDS, [], { space: "space-a" });
  const roster = await scene.call({ kind: "list", after: null, limit: 8 });
  if (roster.kind !== "listed") throw new Error("no desks");
  const [lisbon, kitchen] = roster.desks.map((desk) => desk.id);
  const all: TabView[] = [
    tabFixture({ id: "home", title: "New Tab", url: null, home: true }),
    tabFixture({ id: "a1", title: "Flights", desk_id: lisbon }),
    tabFixture({ id: "loose", title: "Weather" }),
    tabFixture({ id: "k1", title: "Hobs", desk_id: kitchen }),
    tabFixture({ id: "a2", title: "Hotels", desk_id: lisbon }),
  ];
  const nodes: SidebarNodeView[] = all.map((tab) => ({
    id: tab.id,
    parent_id: null,
    section: "today",
    kind: { type: "tab", tab_id: tab.id },
  }));
  desks.connect({ call: (intent) => scene.call(intent) as never });
  await tabs.init();
  await uiCommands.init();
  emitNativeEvent("itemsChanged", {
    projection_revision: revision((projection += 1)),
    profile: { id: "profile-a", name: "Personal", kind: incognito ? "incognito" : "default" },
    spaces: [spaceFixture("space-a", "Personal")],
    active_space_id: "space-a",
    nodes,
    tabs: all,
    active,
    split_group: null,
    home: true,
    selected_desk_id: lisbon,
  });
  if (!incognito) desks.follow(JSON.stringify(["profile-a", "space-a"]), "space-a");
  await page.viewport(420, 900);
  const tree = sidebarTree(tabs.sidebarNodes(), system ? tabs.tabs() : tabs.listedTabs());
  const screen = render(SidebarBody, {
    pinned: tree.pinned,
    today: tree.today,
    splitting: false,
    onSelect: () => {},
    system,
  });
  return { screen };
}

const sentinels = (id: string) => document.querySelectorAll(`[data-zephium-tab-id="${id}"]`).length;

afterEach(() => {
  desks.follow(null);
  desks.connect(null);
  deskFolds.clear();
  tabs.dispose();
  uiCommands.dispose();
  document.body.replaceChildren();
});

const LISBON_FOLD = "Hide the pages of Lisbon";

test("with the system on: the area, Desks, each desk with its pages, then loose Pages", async () => {
  await mount();
  await expect.element(page.getByRole("button", { name: "Kitchen", exact: true })).toBeVisible();
  const order = [
    ...document.querySelectorAll<HTMLElement>(
      ".space-chip, #left-desks-title, .desks .open, .fold, .pages-head, [data-zephium-tab-id]",
    ),
  ].map((node) =>
    node.matches("[data-zephium-tab-id]")
      ? `tab:${node.dataset.zephiumTabId}`
      : (node.getAttribute("aria-label") ?? node.textContent?.trim()),
  );
  expect(order).toEqual([
    "Spaces: Personal",
    "Desks",
    "tab:home",
    LISBON_FOLD,
    "tab:a1",
    "tab:a2",
    "Kitchen",
    "tab:k1",
    "Pages",
    "tab:loose",
  ]);
  for (const id of ["home", "a1", "a2", "k1", "loose"]) expect(sentinels(id)).toBe(1);
  expect(document.querySelector(".inbox")).toBeNull();
  expect(page.getByRole("button", { name: "Show the pages of Kitchen" }).elements()).toHaveLength(
    0,
  );
});

test("with the system off the list is the browser's own: no desks or groups", async () => {
  await mount({ system: false });
  await expect.element(page.getByRole("button", { name: "Weather", exact: true })).toBeVisible();
  expect(document.querySelector(".pages-head")).toBeNull();
  expect(document.querySelector(".fold")).toBeNull();
  expect(sentinels("k1")).toBe(0);
});

test("a private window shows its desk alone, with no list of desks or groups", async () => {
  await mount({ incognito: true, active: "home" });
  await expect.element(page.getByRole("button", { name: "Desk", exact: true })).toBeVisible();
  expect(document.querySelector(".pages-head")).toBeNull();
  expect(page.getByRole("button", { name: "New desk" }).elements()).toHaveLength(0);
});

test("folding a desk keeps only its page in front, and its sentinels stay", async () => {
  await mount();
  const row = (id: string) => document.querySelector<HTMLElement>(`[data-zephium-tab-id="${id}"]`);
  await page.getByRole("button", { name: LISBON_FOLD }).click();
  const fold = page.getByRole("button", { name: "Show the pages of Lisbon" });
  await expect.element(fold).toHaveAttribute("aria-expanded", "false");
  await expect.poll(() => row("a2")?.checkVisibility()).toBe(false);
  expect(row("a1")?.checkVisibility()).toBe(true);
  expect(sentinels("a2")).toBe(1);
  await fold.click();
  await expect.poll(() => row("a2")?.checkVisibility()).toBe(true);
});

test("another desk is one row with its time, its pages kept out of sight", async () => {
  await mount();
  const row = (id: string) => document.querySelector<HTMLElement>(`[data-zephium-tab-id="${id}"]`);
  const kitchen = page.getByRole("button", { name: "Kitchen", exact: true });
  await expect.element(kitchen).toBeVisible();
  expect(document.querySelector(".desk-end[data-when] .when")?.textContent).toBe("1m");
  expect(row("k1")?.checkVisibility()).toBe(false);
  kitchen.element().focus();
  await userEvent.keyboard("{ArrowRight}");
  expect(row("k1")?.checkVisibility()).toBe(false);
  expect(sentinels("k1")).toBe(1);
});

test("the arrows walk the rows: the desks, then their pages", async () => {
  await mount();
  await expect.element(page.getByRole("button", { name: "Kitchen", exact: true })).toBeVisible();
  page.getByRole("button", { name: "Kitchen", exact: true }).element().focus();
  await userEvent.keyboard("{ArrowUp}");
  expect(document.activeElement?.textContent).toContain("Hotels");
  await userEvent.keyboard("{ArrowDown}");
  await userEvent.keyboard("{ArrowDown}");
  expect(document.activeElement?.textContent).toContain("Weather");
});

test("A controlled personal tab stays in its desk and takeover keeps its row", async () => {
  nativeControl.view.mockResolvedValue({
    status: "ok",
    data: {
      id: "lease",
      client: "Codex",
      stopping: false,
      paused: false,
      signed_in: null,
      tabs: [{ id: "a1", host: "example.com", personal: true }],
    },
  });
  nativeControl.takeOver.mockResolvedValue({ status: "ok", data: null });
  await mount();
  const stop = controlledTabs.follow("profile-a");
  try {
    await expect.element(page.getByText("Controlled by Codex")).toBeVisible();
    expect(sentinels("a1")).toBe(1);
    await page.getByRole("button", { name: "Take over", exact: true }).click();
    await expect.element(page.getByText("Controlled by Codex")).not.toBeInTheDocument();
    await expect.element(page.getByRole("button", { name: "Flights", exact: true })).toHaveFocus();
    expect(nativeControl.takeOver).toHaveBeenCalledWith("profile-a", "lease", "a1");
    expect(sentinels("a1")).toBe(1);
  } finally {
    stop();
    controlledTabs.follow(null)();
  }
});

test("Tab walks the area row, the desks heading, the desk in front and its options, then its pages", async () => {
  await mount();
  await expect.element(page.getByRole("button", { name: "Kitchen", exact: true })).toBeVisible();
  page.getByRole("button", { name: "Spaces: Personal" }).element().focus();
  const reached: string[] = [];
  for (let step = 0; step < 7; step++) {
    await userEvent.keyboard(IS_MAC ? "{Alt>}{Tab}{/Alt}" : "{Tab}");
    const focused = document.activeElement;
    reached.push(focused?.getAttribute("aria-label") ?? focused?.textContent?.trim() ?? "");
  }
  // The count is a pointer's way in; the arrows fold from the row itself.
  expect(reached).toEqual([
    "Desks",
    "New desk",
    "Lisbon",
    "Options for Lisbon",
    "Flights",
    "Close Flights",
    "Hotels",
  ]);
});
