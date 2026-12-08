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
import { glanced, glanceFailed, mapSearchWire, TIDES } from "$shared/testing/map-wire";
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
const spaceBar = () => document.querySelector<HTMLElement>(".browser-sidebar .space-bar");
const newTabPlus = () =>
  document.querySelector(
    ".browser-sidebar .space-new-tab, .browser-sidebar .new-tab-slot .new-tab",
  );
const heads = () =>
  [...document.querySelectorAll<HTMLElement>(".search-head button")].map(
    (head) => head.textContent,
  );
const canvasDrawn = () =>
  expect
    .poll(() => one(".home-canvas .svelte-flow__node").length, { timeout: 10_000 })
    .toBeGreaterThan(2);

test("the left side puts the space name before the desk and the desk before the pages", async () => {
  await page.viewport(1440, 900);
  native.searches = fixture.todayWire();
  await open({ tabs: TABS.filter(({ id }) => id !== "tab-g2") });
  await expect.poll(() => row("home")).not.toBeNull();
  expect(one('[data-zephium-tab-id="home"]')).toHaveLength(1);
  const home = row("home")!;
  expect(spaceBar()?.textContent).toContain("Personal");
  expect(spaceBar()!.compareDocumentPosition(home) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
  expect(
    home.compareDocumentPosition(row("wiki")!) & Node.DOCUMENT_POSITION_FOLLOWING,
  ).toBeTruthy();
  expect(newTabPlus()).toBeNull();
  expect(home.closest(".desks")).not.toBeNull();
  expect(home.querySelector("[data-zephium-tab-label]")!.textContent).toBe("New Tab");
  expect(home.querySelector('[aria-current="page"]')).not.toBeNull();
  expect(one("[data-zephium-new-tab]")).toHaveLength(1);
  expect(document.querySelector('[aria-label="Switch between Browse and Work"]')).toBeNull();

  expect(heads()).toEqual(["stripe pricing"]);
  for (const head of document.querySelectorAll(".search-head")) {
    expect(head.querySelector("[aria-expanded], [draggable='true']")).toBeNull();
  }
  const list = [
    ...document.querySelectorAll<HTMLElement>("nav [data-zephium-tab-id], .search-head"),
  ];
  expect(
    list.map((element) => element.dataset.zephiumTabId ?? `head:${element.textContent?.trim()}`),
  ).toEqual(["wiki", "head:stripe pricing", "tab-pricing", "tab-docs", "tab-g1"]);
  // With the desks listed, a search is a lighter second level whose pages stay flush.
  expect(document.querySelector(".search-head[data-quiet]")).not.toBeNull();
  for (const id of ["wiki", "tab-pricing", "tab-g1"])
    expect(row(id)!.classList).not.toContain("tree-leaf");
  // The results page is listed only while it is the page in front.
  expect(row("tab-results")).toBeNull();
  await canvasDrawn();
  expect(document.querySelector('[aria-label="Work"]')).toBeNull();
  // The open search takes the place of the day's words.
  await expect.poll(() => document.querySelector(".desk .day-words")).toBeNull();
  expect(document.querySelector(".desk .figures")).toBeNull();
});

test("asking for the desk while it is in front folds an opened earlier search and restores the day's words", async () => {
  await page.viewport(1440, 900);
  native.searches = fixture.earlierWire();
  await open();
  const folded = () => document.querySelector<HTMLElement>('[data-canvas-stop="s:q-compare"]');
  const words = () => document.querySelector<HTMLElement>(".desk .day-words");
  await expect.poll(() => folded()?.getAttribute("aria-expanded")).toBe("false");
  await expect.poll(() => words()?.style.opacity).toBe("1");

  folded()!.click();
  await expect
    .poll(() => document.querySelector('[data-canvas-stop="p:q-compare/0"]'))
    .not.toBeNull();
  await expect.poll(words).toBeNull();

  row("home")!.querySelector<HTMLElement>(".tab-open")!.click();
  await expect.poll(() => folded()?.getAttribute("aria-expanded")).toBe("false");
  expect(document.querySelector('[data-canvas-stop="p:q-compare/0"]')).toBeNull();
  await expect.poll(() => words()?.style.opacity).toBe("1");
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

// The empty desk is the new tab since 141d062c2: sky, wordmark and time, no day line or figures.
test("the field stays in the top notch when the desk fills; the empty desk is the new tab without figures", async () => {
  await page.viewport(1440, 900);
  const screen = await open({ tabs: [TABS[0]!] });
  const desk = () => document.querySelector<HTMLElement>(".desk")!;
  const field = () => desk().querySelector<HTMLElement>(".field")!;
  await expect.poll(() => document.querySelector(".desk .rest time")).not.toBeNull();
  expect(desk().querySelector('.rest svg.mark[aria-label="Zephium"]')).not.toBeNull();
  expect(desk().querySelector(".day-words, .figure")).toBeNull();
  expect(desk().querySelector('.corner, [aria-label="Settings"]')).toBeNull();
  const position = () => {
    const box = field().getBoundingClientRect();
    const sheet = desk().getBoundingClientRect();
    return { top: box.top - sheet.top, center: box.left + box.width / 2 - sheet.left };
  };
  const empty = position();
  expect(empty.top).toBeCloseTo(0);
  expect(empty.center).toBeCloseTo(desk().getBoundingClientRect().width / 2);
  expect(desk().dataset.docked).toBe("false");
  screen.unmount();
  tabs.dispose();
  surface.dispose();

  native.searches = fixture.todayWire();
  await open();
  await canvasDrawn();
  await expect.poll(() => desk()?.dataset.docked).toBe("true");
  expect(position()).toEqual(empty);
  expect(desk().querySelector(".day-words")).toBeNull();
  expect(desk().querySelector('.corner, [aria-label="Settings"]')).toBeNull();
  const canvas = desk().querySelector(".canvas")!;
  // The fade under the notch moved down with the calmer field in 6b290a835.
  expect(getComputedStyle(canvas).maskImage).toMatch(/linear-gradient\(.+40px.+88px\)/u);
});

test("while the agent is refused, its side of the switch stays quiet and Tab moves on from the field", async () => {
  await page.viewport(1440, 900);
  await open({ tabs: [TABS[0]!] });
  await expect.poll(() => document.querySelector(".desk textarea")).not.toBeNull();
  const input = document.querySelector<HTMLTextAreaElement>(".desk textarea")!;
  expect(input.closest(".field")?.getAttribute("data-mode")).toBe("search");
  expect(document.querySelector(".desk [data-field-dock]")?.getAttribute("data-agent")).toBe(
    "refused",
  );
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
    if (withWork) await canvasDrawn();
    else await expect.poll(() => document.querySelector(".desk .rest time")).not.toBeNull();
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

test("Open Location puts the keyboard in the field on the desk, and F6 goes round the regions", async () => {
  await page.viewport(1440, 900);
  native.searches = fixture.todayWire();
  await open();
  await canvasDrawn();
  const input = document.querySelector<HTMLTextAreaElement>(".desk textarea")!;
  input.blur();
  emitNativeEvent("uiCommand", "url.focus");
  await expect.poll(() => document.activeElement).toBe(input);

  await userEvent.keyboard("{F6}");
  await expect
    .poll(() => document.querySelector(".browser-sidebar")!.contains(document.activeElement))
    .toBe(true);
  await userEvent.keyboard("{F6}");
  await expect
    .poll(() => document.querySelector(".home-canvas")!.contains(document.activeElement))
    .toBe(true);
  await userEvent.keyboard("{F6}");
  await expect.poll(() => document.activeElement).toBe(input);
  await userEvent.keyboard("{Shift>}{F6}{/Shift}");
  await expect
    .poll(() => document.querySelector(".home-canvas")!.contains(document.activeElement))
    .toBe(true);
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
  expect(row("home")!.querySelector('[aria-current="page"]')).toBeNull();
  expect(one("[data-zephium-new-tab]")).toHaveLength(0);

  document.querySelector<HTMLElement>('[aria-label="Pages from stripe pricing"]')!.click();
  await expect.poll(() => native.calls).toContainEqual(["focus", "q-payments"]);
  native.calls = [];
  row("home")!.querySelector<HTMLElement>(".tab-open")!.click();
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
  expect(document.querySelector(".desk-head")).toBeNull();
  // The area switcher moved into the head's row in c32416925; a new tab is the first row under it.
  await expect.poll(() => spaceBar()?.closest(".sidebar-head")).not.toBeNull();
  expect(spaceBar()!.querySelector(".space-new-tab")).toBeNull();
  await expect.poll(newTabPlus).not.toBeNull();
  expect(newTabPlus()!.matches(".new-tab-slot .new-tab")).toBe(true);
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
  expect(newTabPlus()).toBeNull();
});

test("the keyboard goes from the field down into the searches and back", async () => {
  await page.viewport(1440, 900);
  native.searches = fixture.todayWire();
  await open();
  await canvasDrawn();
  const field = document.querySelector<HTMLTextAreaElement>("[data-zephium-new-tab] textarea")!;
  const stop = () => document.activeElement?.getAttribute("data-canvas-stop");
  field.focus();
  await userEvent.keyboard("{ArrowDown}");
  await expect.poll(stop).toBe("p:q-payments/0/pricing");
  await userEvent.keyboard("{ArrowDown}");
  await expect.poll(stop).toMatch(/^[pa]:q-payments\/0\/(?!pricing$)/u);
  await userEvent.keyboard("{Escape}");
  await expect.poll(() => document.activeElement).toBe(field);
  // Nothing still on its way into the canvas takes the keyboard back.
  await new Promise((done) => setTimeout(done, 600));
  expect(document.activeElement).toBe(field);
});

test("a search native showed is not shown again when Home is drawn anew", async () => {
  await page.viewport(1440, 900);
  native.searches = fixture.todayWire();
  const screen = await open();
  await canvasDrawn();
  const marked = () =>
    document
      .querySelector('[data-canvas-stop="p:q-raycast/0/teams"]')
      ?.getAttribute("aria-current");
  emitNativeEvent("homeShow", { search: "q-raycast", slot: 0, entry: "teams" });
  await expect.poll(marked).toBe("true");
  screen.unmount();
  tabs.dispose();
  surface.dispose();

  await open();
  await canvasDrawn();
  await new Promise((done) => setTimeout(done, 300));
  expect(marked()).not.toBe("true");
});

const shots = "../../../../../target/home-app-look";
const SIZES = [
  [1440, 900],
  [1100, 700],
] as const;

async function picture(name: string, theme: string, width: number, height: number) {
  await new Promise((done) => setTimeout(done, 800));
  await page.screenshot({ path: `${shots}/${name}-${theme}-${width}.png` });
  void height;
}

for (const theme of ["light", "dark"])
  for (const [width, height] of SIZES) {
    test(`Home pictures, ${theme}, ${width}`, async () => {
      document.documentElement.dataset.theme = theme;
      await page.viewport(width, height);

      let screen = await open({ tabs: [TABS[0]!, TABS[1]!] });
      await expect.poll(() => row("home")).not.toBeNull();
      await picture("rest", theme, width, height);
      screen.unmount();
      tabs.dispose();
      surface.dispose();

      native.searches = fixture.earlierWire();
      screen = await open();
      await expect
        .poll(() => document.querySelector<HTMLElement>(".desk .day-words")?.style.opacity)
        .toBe("1");
      await expect
        .poll(() =>
          document.querySelector('[data-canvas-stop="s:q-compare"]')?.getAttribute("aria-expanded"),
        )
        .toBe("false");
      await picture("resting-trail", theme, width, height);
      screen.unmount();
      tabs.dispose();
      surface.dispose();

      native.searches = fixture.todayWire();
      screen = await open();
      await canvasDrawn();
      await picture("place-search", theme, width, height);

      emitNativeEvent("homeShow", { search: "q-raycast", slot: 0, entry: "teams" });
      await expect
        .poll(() =>
          document
            .querySelector('[data-canvas-stop="p:q-raycast/0/teams"]')
            ?.getAttribute("aria-current"),
        )
        .toBe("true");
      await picture("return", theme, width, height);
      screen.unmount();
      tabs.dispose();
      surface.dispose();

      screen = await open({ active: "tab-results" });
      await expect.poll(() => row("tab-results")).not.toBeNull();
      await picture("two-groups", theme, width, height);
      screen.unmount();
      tabs.dispose();
      surface.dispose();

      native.searches = [
        mapSearchWire({
          list: TIDES,
          glances: [
            glanced(3, "noaa", { text: "Tide predictions and water levels for every station." }),
            glanced(4, "britannica", {
              text: "Tide, any of the cyclic deformations of one astronomical body.",
              facts: [{ kind: "date", which: "published", date: "2026-03-04" }],
            }),
            glanceFailed(5, "khan", "unreadable"),
            glanced(6, "yt1", { facts: [{ kind: "duration", seconds: 754 }] }),
          ],
        }),
      ];
      await userEvent.hover(document.body, { position: { x: 4, y: 4 } });
      screen = await open();
      const node = () =>
        document.querySelector<HTMLElement>('[data-canvas-stop="d:q-tides/britannica"]');
      await expect.poll(node, { timeout: 10_000 }).not.toBeNull();
      expect(document.querySelectorAll(".map .destination")).toHaveLength(TIDES.length);
      await picture("map-search", theme, width, height);
      await userEvent.hover(node()!);
      await expect
        .poll(() => document.querySelector(".map-layer .card")?.getAttribute("aria-label"))
        .toBe("About Tide | Definition, causes and types");
      await picture("map-card", theme, width, height);
      screen.unmount();
      tabs.dispose();
      surface.dispose();

      // Classic draws today's new tab with no mode switch.
      await open({ home: false, tabs: TABS.map((tab) => ({ ...tab, home: false })) });
      await expect.poll(() => one("[data-zephium-new-tab]").length).toBe(1);
      expect(document.querySelector('[aria-label="Switch between Browse and Work"]')).toBeNull();
      await picture("classic", theme, width, height);
    }, 60_000);
  }
