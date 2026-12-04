import { afterEach, expect, test, vi } from "vitest";
import { page } from "vitest/browser";
import { render } from "vitest-browser-svelte";
import "$styles/global.css";
import type { SidebarNodeView, TabView } from "$shared/ipc/bindings";
import { emitNativeEvent } from "$shared/testing/native-events";
import { revision, spaceFixture, tabFixture } from "$shared/testing/fixtures";
import { deskScene } from "$shared/testing/desk-scenes";
import { desks } from "$domain/desks";
import { tabs } from "$domain/tabs";
import { uiCommands } from "$domain/ui-commands";
import { IS_WINDOWS } from "$shared/platform";
import LeftSideLook from "./LeftSideLook.svelte";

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
vi.mock("$domain/inbox", () => ({
  InboxBadge: class {
    value = { needs_you: 1, results: 0, updates: 0, captures: 0 };
    start = async () => {};
    dispose() {}
  },
}));
vi.mock("$domain/tasks", () => ({
  TodayCounts: class {
    value = { today: 3, overdue: 0 };
    start = async () => {};
    dispose() {}
  },
}));

const SEEDS = [
  { title: "Lisbon in March", ago: 0 },
  { title: "Kitchen", ago: 60_000 },
  { title: "Taxes 2026", ago: 120_000 },
];

afterEach(() => {
  desks.follow(null);
  desks.connect(null);
  tabs.dispose();
  uiCommands.dispose();
  document.body.replaceChildren();
  delete document.documentElement.dataset.theme;
});

for (const theme of ["light", "dark"] as const)
  test(`the left side, ${theme}`, async () => {
    document.documentElement.dataset.theme = theme;
    const scene = deskScene(SEEDS, [], { space: "space-a" });
    const roster = await scene.call({ kind: "list", after: null, limit: 8 });
    if (roster.kind !== "listed") throw new Error("no desks");
    const [lisbon, kitchen] = roster.desks.map((desk) => desk.id);
    const flights = { id: "search-flights", text: "flights to lisbon in march", results: false };
    const all: TabView[] = [
      tabFixture({ id: "home", title: "New Tab", url: null, home: true }),
      tabFixture({ id: "a1", title: "TAP Air Portugal", desk_id: lisbon, search: flights }),
      tabFixture({ id: "a2", title: "Ryanair: Lisbon", desk_id: lisbon, search: flights }),
      tabFixture({ id: "a3", title: "Alfama apartments", desk_id: lisbon }),
      tabFixture({ id: "k1", title: "Induction hobs compared", desk_id: kitchen }),
      tabFixture({ id: "loose", title: "Weather in Lisbon" }),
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
      projection_revision: revision(500),
      profile: { id: "profile-a", name: "Personal", kind: "default" },
      spaces: [spaceFixture("space-a", "Personal")],
      active_space_id: "space-a",
      nodes,
      tabs: all,
      active: "a1",
      split_group: null,
      home: true,
      selected_desk_id: lisbon,
    });
    desks.follow(JSON.stringify(["profile-a", "space-a"]), "space-a");
    await page.viewport(260, 560);
    document.body.style.cssText = "margin:0;block-size:560px";
    render(LeftSideLook);
    await expect
      .element(page.getByRole("button", { name: "Show the pages of Kitchen" }))
      .toBeVisible();
    // The desk's pages hang from it, and the pages found by one search from that search.
    // A folded desk keeps its rows hidden, branches and all.
    const shown = () => document.querySelectorAll(".desks li:not(.hidden) > .branch").length;
    await expect.poll(shown).toBe(4);
    await new Promise((resolve) => setTimeout(resolve, 500));
    await page.screenshot({
      path: `../../../../../target/look/left-side/left-${IS_WINDOWS ? "windows" : "mac"}-${theme}.png`,
    });
  });
