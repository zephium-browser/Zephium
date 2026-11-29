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
import { uiCommands } from "$domain/ui-commands";
import { IS_MAC } from "$shared/platform";
import SidebarBody from "../components/SidebarBody.svelte";
import { sidebarTree } from "../lib/sidebar-model";
import { deskFolds } from "../lib/desk-folds.svelte";

vi.mock("$shared/ipc/bindings", async () => {
  const { mockBindings } = await import("$shared/testing/bindings");
  const ok = async () => ({ accepted: true, operation_id: null });
  return mockBindings({
    tabsBootstrap: async () => {},
    tabsOpen: ok,
    tabsActivate: ok,
    keymapEntries: async () => [],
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
  const open = vi.fn();
  const screen = render(SidebarBody, {
    pinned: tree.pinned,
    today: tree.today,
    splitting: false,
    onSelect: () => {},
    system,
    inbox: { current: false, open },
  });
  return { screen, open };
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

test("with the system on: Space, Inbox, Desks, then each desk's pages and loose ones last", async () => {
  const { open } = await mount();
  await expect.element(page.getByRole("button", { name: "Kitchen, 1 page" })).toBeVisible();
  const order = [
    ...document.querySelectorAll<HTMLElement>(
      ".space-chip, .inbox, #left-desks-title, .group-head button, [data-zephium-tab-id]",
    ),
  ].map((node) =>
    node.matches("[data-zephium-tab-id]")
      ? `tab:${node.dataset.zephiumTabId}`
      : (node.getAttribute("aria-label") ?? node.textContent?.trim()),
  );
  expect(order).toEqual([
    "Spaces — Personal",
    "Inbox",
    "Desks",
    "tab:home",
    "Lisbon, 2 pages",
    "tab:a1",
    "tab:a2",
    "Kitchen, 1 page",
    "tab:k1",
    "tab:loose",
  ]);
  for (const id of ["home", "a1", "a2", "k1", "loose"]) expect(sentinels(id)).toBe(1);
  await page.getByRole("button", { name: "Inbox" }).click();
  expect(open).toHaveBeenCalledOnce();
});

test("with the system off the list is the browser's own: no Inbox, desks or groups", async () => {
  await mount({ system: false });
  await expect.element(page.getByRole("button", { name: "Weather", exact: true })).toBeVisible();
  expect(document.querySelector(".inbox")).toBeNull();
  expect(document.querySelector(".group-head")).toBeNull();
  expect(sentinels("k1")).toBe(0);
});

test("a private window shows its desk alone, with no Inbox, list of desks or groups", async () => {
  await mount({ incognito: true, active: "home" });
  await expect.element(page.getByRole("button", { name: "Desk", exact: true })).toBeVisible();
  expect(document.querySelector(".inbox")).toBeNull();
  expect(document.querySelector(".group-head")).toBeNull();
  expect(page.getByRole("button", { name: "New desk" }).elements()).toHaveLength(0);
});

test("folding a desk keeps only its page in front, and its sentinels stay", async () => {
  await mount();
  const head = page.getByRole("button", { name: "Lisbon, 2 pages" });
  const row = (id: string) => document.querySelector<HTMLElement>(`[data-zephium-tab-id="${id}"]`);
  await head.click();
  await expect.element(head).toHaveAttribute("aria-expanded", "false");
  await expect.poll(() => row("a2")?.checkVisibility()).toBe(false);
  expect(row("a1")?.checkVisibility()).toBe(true);
  expect(sentinels("a2")).toBe(1);
  await head.click();
  await expect.poll(() => row("a2")?.checkVisibility()).toBe(true);
});

test("Tab walks the Space row, Inbox, the desks, then the pages", async () => {
  await mount();
  await expect.element(page.getByRole("button", { name: "Kitchen, 1 page" })).toBeVisible();
  page.getByRole("button", { name: "Spaces — Personal" }).element().focus();
  const reached: string[] = [];
  for (let step = 0; step < 6; step++) {
    await userEvent.keyboard(IS_MAC ? "{Alt>}{Tab}{/Alt}" : "{Tab}");
    const focused = document.activeElement;
    reached.push(focused?.getAttribute("aria-label") ?? focused?.textContent?.trim() ?? "");
  }
  expect(reached).toEqual(["Inbox", "New desk", "Lisbon", "Kitchen", "Lisbon, 2 pages", "Flights"]);
});
