import "$styles/global.css";
import { afterEach, beforeAll, beforeEach, expect, test, vi } from "vitest";
import { render } from "vitest-browser-svelte";
import { page, userEvent } from "vitest/browser";
import type { ItemsState, SidebarNodeView, TabView } from "$shared/ipc/bindings";
import { emitNativeEvent } from "$shared/testing/native-events";
import { revision, spaceFixture, tabFixture } from "$shared/testing/fixtures";
import { surface } from "$domain/surface";
import { uiCommands } from "$domain/ui-commands";
import { tabs } from "$domain/tabs";
import { init as showing } from "$session/home-show.svelte";
import * as sidebar from "$session/sidebar-mode.svelte";
import * as fixture from "$shared/testing/home-scenes";
import Shell from "../Shell.svelte";

const native = vi.hoisted(() => ({
  searches: [] as unknown[],
  calls: [] as unknown[][],
}));

// The new tab is drawn here as on macOS; NewTabMaterial covers Windows' caption band.
vi.mock("$shared/platform", () => ({ IS_MAC: true, IS_WINDOWS: false }));
vi.mock("$shared/ipc/bindings", async () => {
  const { mockBindings } = await import("$shared/testing/bindings");
  const { snapshot } = await import("$shared/testing/home-wire");
  const record =
    (name: string) =>
    async (...args: unknown[]) => {
      native.calls.push([name, ...args]);
      return { accepted: true, operation_id: null } as never;
    };
  return mockBindings({
    pagePermissionCardHost: async () => {},
    tabsBootstrap: async () => {},
    tabsActivate: record("activate"),
    sidebarSetHidden: async () => {},
    sidebarPeek: async () => {},
    sidebarSetWidth: async () => {},
    sidebarResize: async () => false,
    sidebarResizeGuide: async () => true,
    settingGet: async () => null,
    settingSet: async () => ({ accepted: true, operation_id: null }),
    timeCall: async () => ({ kind: "focus_days" as const, days: [] }),
    blockerStats: async () => ({
      status: "ok" as const,
      data: { today: 1284, last7Days: 9120, days: [1100, 1250, 1400, 1310, 1380, 1396, 1284] },
    }),
    homeSnapshot: async () => snapshot(native.searches as never) as never,
    homeOpenTarget: record("open"),
    homeOpenResults: record("results"),
    homeFocusSearch: record("focus"),
    homeForgetSearch: record("forget"),
  });
});

beforeAll(async () => {
  await uiCommands.init();
  await showing();
});
beforeEach(() => {
  native.searches = [];
  native.calls = [];
});
afterEach(() => {
  // A command is the last one seen until another arrives; leave none pending.
  emitNativeEvent("uiCommand", "test.settled");
  sidebar.setMode("default");
  surface.dispose();
  tabs.dispose();
  document.documentElement.dataset.theme = "dark";
});

const PAYMENTS = { id: "q-payments", text: "stripe pricing", results: false };
const GRINDERS = { id: "q-grinders", text: "best espresso grinder for beginners", results: false };

const TABS: TabView[] = [
  tabFixture({ id: "home", title: "New Tab", url: null, home: true }),
  tabFixture({ id: "wiki", title: "Wikipedia", url: "https://wikipedia.example/" }),
  tabFixture({
    id: "tab-pricing",
    title: "Pricing & fees | Stripe",
    url: "https://stripe.example/pricing",
    search: PAYMENTS,
  }),
  tabFixture({
    id: "tab-docs",
    title: "Stripe Docs",
    url: "https://stripe.example/docs",
    search: PAYMENTS,
  }),
  tabFixture({
    id: "tab-results",
    title: "stripe pricing - Search",
    url: "https://search.example/?q",
    search: { ...PAYMENTS, results: true },
  }),
  tabFixture({
    id: "tab-g1",
    title: "The best espresso grinders, tested",
    url: "https://seriouseats.example/",
    search: GRINDERS,
  }),
  tabFixture({
    id: "tab-g2",
    title: "Grinder advice for a first machine",
    url: "https://reddit.example/",
    search: GRINDERS,
  }),
];

let projection = 100;

async function open(
  options: {
    active?: string;
    home?: boolean;
    incognito?: boolean;
    tabs?: TabView[];
    kept?: string[];
  } = {},
) {
  await surface.init();
  await tabs.init();
  projection += 1;
  // Tab views are kept across a test and admit only newer revisions.
  const all = (options.tabs ?? TABS).map((tab) => ({
    ...tab,
    projection_revision: revision(projection),
  }));
  const nodes: SidebarNodeView[] = all.map((tab) => ({
    id: tab.id,
    parent_id: null,
    section: options.kept?.includes(tab.id) ? "favorites" : "today",
    kind: { type: "tab", tab_id: tab.id },
  }));
  const items: ItemsState = {
    projection_revision: revision(projection),
    profile: options.incognito
      ? { id: "private", name: "Private", kind: "incognito" }
      : { id: "profile-a", name: "Personal", kind: "default" },
    spaces: [spaceFixture("space-a", "Personal")],
    active_space_id: "space-a",
    nodes,
    tabs: all,
    active: options.active ?? "home",
    split_group: null,
    home: options.home ?? true,
  };
  emitNativeEvent("itemsChanged", items);
  return render(Shell);
}

const one = (selector: string) => document.querySelectorAll(selector);
const row = (id: string) => document.querySelector<HTMLElement>(`[data-zephium-tab-id="${id}"]`);
const todayRow = () => document.querySelector<HTMLElement>(".browser-sidebar [data-today-row]");
const spaceChip = () => document.querySelector<HTMLElement>(".browser-sidebar .space-chip");
const newTabPlus = () =>
  document.querySelector(".browser-sidebar .tab-add, .browser-sidebar .new-tab-slot .new-tab");
const heads = () =>
  [...document.querySelectorAll<HTMLElement>(".search-head button")].map(
    (head) => head.textContent,
  );
test("Today leads the scroller, Tabs has a plus, and the Space chip is in the dock", async () => {
  await page.viewport(1440, 900);
  await open({ tabs: TABS.filter(({ id }) => id !== "tab-g2") });
  await expect.poll(todayRow).not.toBeNull();
  expect(todayRow()?.closest(".tab-scroller")).not.toBeNull();
  expect(todayRow()?.getAttribute("aria-current")).toBe("page");
  expect(
    todayRow()!.compareDocumentPosition(newTabPlus()!) & Node.DOCUMENT_POSITION_FOLLOWING,
  ).toBeTruthy();
  expect(spaceChip()?.closest("footer")).not.toBeNull();
  expect(spaceChip()?.textContent).toContain("Personal");
  expect(heads()).toEqual(["stripe pricing"]);
  expect(row("tab-results")).toBeNull();
  expect(one("[data-zephium-new-tab]")).toHaveLength(1);
  expect(one('[data-zephium-tab-id="home"]')).toHaveLength(1);
  expect(row("home")?.querySelector("[data-zephium-tab-label]")?.textContent).toBe("New Tab");
});

test("with the desk in front the column has no page controls; a page brings them back", async () => {
  await page.viewport(1440, 900);
  native.searches = fixture.todayWire();
  const screen = await open();
  await expect.poll(() => row("home")).not.toBeNull();
  for (const name of ["Back", "Forward", "Reload"])
    expect(document.querySelector(`.browser-sidebar [aria-label="${name}"]`)).toBeNull();
  // The address waits out of sight, still there for native to read on return.
  const address = document.querySelector<HTMLInputElement>("[data-zephium-address]")!;
  expect(address).not.toBeNull();
  expect(address.checkVisibility()).toBe(false);
  expect(address.closest("[inert]")).not.toBeNull();
  screen.unmount();
  tabs.dispose();
  surface.dispose();

  await open({ active: "wiki" });
  await expect
    .poll(() => document.querySelector('.browser-sidebar [aria-label="Reload"]'))
    .not.toBeNull();
  expect(document.querySelector<HTMLButtonElement>('[aria-label="Reload"]')!.disabled).toBe(false);
  expect(
    document.querySelector<HTMLInputElement>("[data-zephium-address]")!.checkVisibility(),
  ).toBe(true);
  expect(document.querySelector(".desk")).toBeNull();
});

test("an empty desk shows a wordmark without the day figures", async () => {
  await page.viewport(1440, 900);
  const screen = await open({ tabs: [TABS[0]!] });
  await expect.element(screen.getByRole("img", { name: "Zephium" })).toBeVisible();
  expect(document.querySelector(".desk [data-today-overview]")).toBeNull();
  await expect.element(screen.getByRole("button", { name: "Attach" })).toBeVisible();
});

test("while the agent is refused, the switch is absent and Tab moves on from the field", async () => {
  await page.viewport(1440, 900);
  await open({ tabs: [TABS[0]!] });
  await expect.poll(() => document.querySelector(".desk textarea")).not.toBeNull();
  const input = document.querySelector<HTMLTextAreaElement>(".desk textarea")!;
  expect(input.closest(".field")?.getAttribute("data-mode")).toBe("search");
  expect(document.querySelector('.desk [role="radiogroup"]')).toBeNull();
  input.focus();
  await userEvent.keyboard("{Tab}");
  await expect.poll(() => document.activeElement).not.toBe(input);
});

test.each([false, true])(
  "kept apps stay at the foot with work on the desk: %s",
  async (withWork) => {
    await page.viewport(1440, 900);
    if (withWork) native.searches = fixture.todayWire();
    const screen = await open({ kept: ["wiki"] });
    const kept = () => row("wiki")?.closest(".browser-sidebar footer.dock");
    await expect.poll(kept).not.toBeNull();
    await expect
      .element(screen.getByRole("button", { name: "Wikipedia", exact: true }))
      .toBeVisible();
    expect(one('[data-zephium-tab-id="wiki"]')).toHaveLength(1);

    sidebar.setMode("compact");
    await expect.poll(() => kept()?.getAttribute("data-compact")).toBe("true");
    expect(row("wiki")?.closest(".rail-sites")).not.toBeNull();
    expect(one('[data-zephium-tab-id="wiki"]')).toHaveLength(1);
  },
);

test("Open Location and slash focus the field, and F6 reaches the left side", async () => {
  await page.viewport(1440, 900);
  await open();
  await expect.poll(() => document.querySelector(".desk textarea")).not.toBeNull();
  const input = document.querySelector<HTMLTextAreaElement>(".desk textarea")!;
  input.blur();
  emitNativeEvent("uiCommand", "url.focus");
  await expect.poll(() => document.activeElement).toBe(input);
  await userEvent.keyboard("{F6}");
  await expect
    .poll(() => document.querySelector(".browser-sidebar")!.contains(document.activeElement))
    .toBe(true);
  await userEvent.keyboard("/");
  await expect.poll(() => document.activeElement).toBe(input);
});

test("icons only is a width the person keeps, with a way back to the full side", async () => {
  await page.viewport(1440, 900);
  sidebar.setMode("compact");
  await open();
  const full = page.getByRole("button", { name: "Show the full left side" });
  await expect.element(full).toBeVisible();
  expect(document.querySelector('[aria-label="Switch between Browse and Work"]')).toBeNull();
  await full.click();
  await expect.poll(() => sidebar.sidebarMode()).toBe("default");
});

test("a group's header shows Home at its search, and asking for the desk from a page activates it", async () => {
  await page.viewport(1440, 900);
  native.searches = fixture.todayWire();
  await open({ active: "tab-results" });
  await expect.poll(() => row("tab-results")).not.toBeNull();
  expect(todayRow()?.getAttribute("aria-current")).toBeNull();
  expect(one("[data-zephium-new-tab]")).toHaveLength(0);

  document.querySelector<HTMLElement>('[aria-label="Pages from stripe pricing"]')!.click();
  await expect.poll(() => native.calls).toContainEqual(["focus", "q-payments"]);
  native.calls = [];
  todayRow()!.click();
  await expect.poll(() => native.calls).toEqual([["activate", "home"]]);
  expect(document.querySelector(".desk")).toBeNull();
});

test("in icons only the desk leads the column and each group starts on a hairline", async () => {
  await page.viewport(1440, 900);
  native.searches = fixture.todayWire();
  sidebar.setMode("compact");
  await open();
  await expect.poll(() => row("home")).not.toBeNull();
  const rail = [...document.querySelectorAll<HTMLElement>("[data-zephium-tab-id]")].map(
    (element) => element.dataset.zephiumTabId,
  );
  expect(rail[0]).toBe("home");
  expect(rail).not.toContain("tab-results");
  expect(one("[data-zephium-tab-id='home']")).toHaveLength(1);
  expect(row("tab-pricing")!.classList).toContain("rail-group");
  expect(row("tab-g1")!.classList).toContain("rail-group");
  expect(row("tab-docs")!.classList).not.toContain("rail-group");
});

test("classic mode draws today's new tab without a mode switch", async () => {
  await page.viewport(1440, 900);
  native.searches = fixture.todayWire();
  const classic = TABS.map((tab) => (tab.home ? { ...tab, home: false } : tab));
  await open({ home: false, tabs: classic });
  expect(document.querySelector('[aria-label="Switch between Browse and Work"]')).toBeNull();
  expect(document.querySelector(".search-head")).toBeNull();
  expect(todayRow()).toBeNull();
  expect(newTabPlus()).not.toBeNull();
  expect(one("[data-zephium-new-tab]")).toHaveLength(1);
  await new Promise((done) => setTimeout(done, 500));
  expect(document.querySelector(".home-canvas")).toBeNull();
  expect(document.querySelector('[aria-label="Work"][aria-pressed]')).toBeNull();
});

test("a private window draws Home with a quiet line that nothing is remembered", async () => {
  await page.viewport(1440, 900);
  await open({ incognito: true, tabs: [TABS[0]!] });
  await expect
    .poll(() => document.body.textContent ?? "")
    .toContain("Nothing you search in a private window is remembered.");
  expect(one("[data-zephium-new-tab]")).toHaveLength(1);
  expect(document.querySelector(".desk .day-words, .desk .line")).toBeNull();
  expect(todayRow()).toBeNull();
});
