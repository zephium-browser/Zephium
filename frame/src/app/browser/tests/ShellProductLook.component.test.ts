import "$styles/global.css";
import { afterEach, beforeAll, expect, test, vi } from "vitest";
import { render } from "vitest-browser-svelte";
import { commands, page } from "vitest/browser";
import { frameFootprint } from "$shared/testing/frame-footprint";
import type { SidebarNodeView, TabView } from "$shared/ipc/bindings";
import { emitNativeEvent } from "$shared/testing/native-events";
import { revision, spaceFixture, tabFixture } from "$shared/testing/fixtures";
import { deskScene } from "$shared/testing/desk-scenes";
import { desks } from "$domain/desks";
import { favicons } from "$domain/favicons";
import { surface } from "$domain/surface";
import { tabs } from "$domain/tabs";
import { uiCommands } from "$domain/ui-commands";
import * as launch from "$session/motion.svelte";
import * as sidebar from "$session/sidebar-mode.svelte";
import * as tools from "$session/tools.svelte";
import { updates } from "$domain/updates";
import { updateNotices } from "$features/updates";
import Shell from "../Shell.svelte";

// Real brand art, read as files so the look harness needs no other module's internals.
function mark(name: string) {
  return new URL(`../../../features/onboarding/marks/${name}.svg`, import.meta.url).href;
}
const gmail = mark("gmail");
const github = mark("github");
const youtube = mark("youtube");
const linear = mark("linear");
const notion = mark("notion");
const slack = mark("slack");
const calendar = mark("google-calendar");
const figma = mark("figma");
const spotify = mark("spotify");

const voice = vi.hoisted(() => ({ request: "" }));
vi.mock("$shared/platform", () => ({ IS_MAC: true, IS_WINDOWS: false }));
vi.mock("$shared/ipc/bindings", async () => {
  const { mockBindings } = await import("$shared/testing/bindings");
  const { snapshot } = await import("$shared/testing/home-wire");
  const ok = async () => ({ accepted: true, operation_id: null }) as never;
  return mockBindings({
    homeSnapshot: async () => snapshot([]) as never,
    timeCall: async () => ({ kind: "focus_days" as const, days: [] }),
    pagePermissionCardHost: async () => {},
    tabsBootstrap: async () => {},
    tabsActivate: ok,
    tabsOpen: ok,
    sidebarSetHidden: async () => {},
    sidebarPeek: async () => {},
    sidebarSetWidth: async () => {},
    sidebarResize: async () => false,
    sidebarResizeGuide: async () => true,
    settingGet: async (key: string) => (key === "notice.seen-version" ? "1.0.6" : null),
    aboutInfo: async () => ({ version: "1.1.0", os: "macOS 26.1.0", arch: "aarch64" }),
    updateStatus: async () => ({ state: "upToDate" }) as never,
    updateHighlights: async () => null,
    settingSet: ok,
    keymapEntries: async () => [],
    voiceStart: async (request: string) => {
      voice.request = request;
      return { take: 9, engine: "on_device" as const, fault: null };
    },
    voiceStop: async () => true,
    voiceCancel: async () => true,
    ...(import.meta.env.VITE_FRAME_COST
      ? (await import("./tool-memory-fixture")).toolMemoryFixture("profile-a")
      : {}),
  });
});
vi.mock("$domain/inbox", () => ({
  InboxBadge: class {
    value = { needs_you: 2, results: 0, updates: 0, captures: 0 };
    start = async () => {};
    dispose() {}
  },
  InboxSession: class {
    items = [];
    start = async () => {};
    dispose() {}
  },
}));
vi.mock("$domain/tasks", async (original) => ({
  ...(await original<object>()),
  TodayCounts: class {
    value = { today: 3, overdue: 0 };
    start = async () => {};
    dispose() {}
  },
}));

const MARKS: Record<string, string> = {
  "mail.google.com": gmail,
  "github.com": github,
  "www.youtube.com": youtube,
  "linear.app": linear,
  "www.notion.so": notion,
  "app.slack.com": slack,
  "calendar.google.com": calendar,
  "www.figma.com": figma,
  "open.spotify.com": spotify,
};

/** A plain mark for sites without art at hand, drawn as native would raster a real favicon. */
const PLAIN: Record<string, [string, string]> = {
  "www.flytap.com": ["#00a05f", "#ffffff"],
  "www.airbnb.com": ["#ff385c", "#ffffff"],
  "www.ryanair.com": ["#073590", "#f1c933"],
  "www.timeout.com": ["#e4002b", "#ffffff"],
  "www.theverge.com": ["#5200ff", "#ffffff"],
  "news.ycombinator.com": ["#ff6600", "#ffffff"],
  "en.wikipedia.org": ["#ffffff", "#000000"],
  "www.weather.com": ["#1b4de4", "#ffffff"],
};

async function raster(host: string): Promise<string> {
  const canvas = document.createElement("canvas");
  canvas.width = canvas.height = 32;
  const context = canvas.getContext("2d")!;
  const art = MARKS[host];
  if (art) {
    const image = new Image();
    image.src = art;
    await image.decode();
    context.drawImage(image, 2, 2, 28, 28);
  } else {
    const [fill] = PLAIN[host] ?? ["#888", "#fff"];
    context.fillStyle = fill;
    context.beginPath();
    context.roundRect(2, 2, 28, 28, 7);
    context.fill();
  }
  const { data } = context.getImageData(0, 0, 32, 32);
  let binary = "";
  for (const byte of data) binary += String.fromCharCode(byte);
  return btoa(binary);
}

const site = (id: string, title: string, url: string, extra: Partial<TabView> = {}): TabView =>
  tabFixture({
    id,
    title,
    url,
    icon: { origin: new URL(url).origin, revision: "a" },
    ...extra,
  });

beforeAll(async () => {
  await uiCommands.init();
});
afterEach(() => {
  tools.close();
  sidebar.setMode("default");
  desks.follow(null);
  desks.connect(null);
  favicons.dispose();
  surface.dispose();
  tabs.dispose();
  document.body.replaceChildren();
});

let projection = 900;

async function paint(options: { active: string; kept?: boolean | "one"; deskInFront?: boolean }) {
  launch.dispose();
  const scene = deskScene(
    [
      { title: "Lisbon in March", requests: ["flights to lisbon in march"], ago: 0 },
      { title: "Standing desks under $400", ago: 3_600_000 },
      { title: "Induction hobs", ago: 86_400_000 },
    ],
    [],
    { space: "space-a" },
  );
  const roster = await scene.call({ kind: "list", after: null, limit: 8 });
  if (roster.kind !== "listed") throw new Error("no desks");
  const [lisbon, standing] = roster.desks.map((desk) => desk.id);
  const flights = { id: "search-flights", text: "flights to lisbon in march", results: false };
  const kept =
    options.kept === false
      ? []
      : options.kept === "one"
        ? [site("k-github", "GitHub", "https://github.com/")]
        : [
            site("k-gmail", "Inbox (3) - Gmail", "https://mail.google.com/mail/u/0/"),
            site("k-cal", "Google Calendar", "https://calendar.google.com/"),
            site("k-github", "GitHub", "https://github.com/"),
            site("k-linear", "Linear", "https://linear.app/"),
            site("k-slack", "Slack", "https://app.slack.com/"),
            site("k-youtube", "YouTube", "https://www.youtube.com/"),
          ];
  const all: TabView[] = [
    ...kept,
    tabFixture({ id: "home", title: "New Tab", url: null, home: true, desk_id: lisbon }),
    site("a1", "Flights to Lisbon | TAP Air Portugal", "https://www.flytap.com/en-us/", {
      desk_id: lisbon,
      search: flights,
    }),
    site("a2", "Lisbon flights from €39 - Ryanair", "https://www.ryanair.com/lisbon", {
      desk_id: lisbon,
      search: flights,
    }),
    site("a4", "Alfama apartments with a view - Airbnb", "https://www.airbnb.com/lisbon", {
      desk_id: lisbon,
    }),
    site("a3", "The 30 best things to do in Lisbon", "https://www.timeout.com/lisbon", {
      desk_id: lisbon,
    }),
    site("s1", "Flexispot E7 review | The Verge", "https://www.theverge.com/e7", {
      desk_id: standing,
    }),
    site("l1", "Hacker News", "https://news.ycombinator.com/"),
    site("l2", "Lisbon - Wikipedia", "https://en.wikipedia.org/wiki/Lisbon"),
    site("l3", "Notion – Product roadmap", "https://www.notion.so/roadmap"),
  ];
  const nodes: SidebarNodeView[] = all.map((tab) => ({
    id: tab.id,
    parent_id: null,
    section: tab.id.startsWith("k-") ? "favorites" : "today",
    kind: { type: "tab", tab_id: tab.id },
  }));
  desks.connect({ call: (intent) => scene.call(intent) as never });
  await surface.init();
  await tabs.init();
  await favicons.init();
  const origins = [...new Set(all.flatMap((tab) => (tab.url ? [new URL(tab.url).host] : [])))];
  emitNativeEvent("favicons", {
    surface: "chrome",
    profile_id: "profile-a",
    entries: await Promise.all(
      origins.map(async (host) => ({
        origin: `https://${host}`,
        revision: "a",
        rgba: await raster(host),
      })),
    ),
  });
  emitNativeEvent("itemsChanged", {
    projection_revision: revision((projection += 1)),
    profile: { id: "profile-a", name: "Personal", kind: "default" },
    spaces: [spaceFixture("space-a", "Personal")],
    active_space_id: "space-a",
    nodes,
    tabs: all,
    active: options.active,
    split_group: null,
    home: true,
    selected_desk_id: lisbon,
  });
  desks.follow(JSON.stringify(["profile-a", "space-a"]), "space-a");
  return render(Shell);
}

const shots = "../../../../../target/look/shell";
const settle = () => new Promise((resolve) => setTimeout(resolve, 900));

test.skipIf(!import.meta.env.VITE_FRAME_COST)(
  "sidebar tool memory",
  { timeout: 120_000 },
  async () => {
    await page.viewport(1200, 800);
    const screen = await paint({ active: "a1" });
    await settle();
    const ids = [
      ...screen.container.querySelectorAll<HTMLButtonElement>(".tool-strip button[data-tool]"),
    ].map((button) => button.dataset.tool!);
    expect(ids.length).toBeGreaterThan(0);
    const samples = [];
    for (const id of ids) {
      const before = await frameFootprint();
      const button = screen.container.querySelector<HTMLButtonElement>(
        `.tool-strip button[data-tool="${id}"]`,
      )!;
      button.click();
      await expect.poll(() => tools.activeTool()).toBe(id);
      await expect
        .poll(() =>
          screen.container.querySelector(
            `.tool-panel .shared-tool[data-tool="${id}"] .shared-tool-content`,
          ),
        )
        .not.toBeNull();
      await settle();
      const open = await frameFootprint();
      await screen.getByRole("button", { name: "Back", exact: true }).click();
      await expect.poll(() => screen.container.querySelector(".tool-panel")).toBeNull();
      await settle();
      samples.push({ id, before, open, closed: await frameFootprint() });
    }
    await commands.writeFile(
      "./node_modules/.cache/frame-cost-tools.json",
      JSON.stringify(samples, null, 2),
    );
    await screen.unmount();
  },
);

for (const theme of ["light", "dark"] as const)
  for (const [width, height] of [
    [1200, 800],
    [1600, 1000],
  ] as const)
    test(`the window with a page in front, ${theme}, ${width}`, async () => {
      document.documentElement.dataset.theme = theme;
      await page.viewport(width, height);
      await paint({ active: "a1" });
      await expect.poll(() => document.querySelector('[data-zephium-tab-id="a1"]')).not.toBeNull();
      await settle();
      await page.screenshot({ path: `${shots}/window-page-${theme}-${width}.png` });
    });

for (const theme of ["light", "dark"] as const)
  test(`one kept app is a tile of the grid, never a bar across it, ${theme}`, async () => {
    document.documentElement.dataset.theme = theme;
    await page.viewport(1200, 800);
    await paint({ active: "a1", kept: "one" });
    await expect.poll(() => document.querySelector(".dock-sites li")).not.toBeNull();
    await settle();
    const grid = document.querySelector<HTMLElement>(".dock-sites")!.getBoundingClientRect();
    const tile = document.querySelector<HTMLElement>(".dock-sites li")!.getBoundingClientRect();
    expect(tile.width).toBeLessThan(grid.width / 2);
    expect(tile.left - grid.left).toBeLessThan(1);
    await page.screenshot({ path: `${shots}/kept-one-${theme}.png` });
  });

for (const theme of ["light", "dark"] as const)
  test(`the window with the desk in front, ${theme}`, async () => {
    document.documentElement.dataset.theme = theme;
    await page.viewport(1200, 800);
    await paint({ active: "home" });
    await expect.poll(() => document.querySelector(".search-row")).not.toBeNull();
    await settle();
    await page.screenshot({ path: `${shots}/window-desk-${theme}-1200.png` });
  });

for (const theme of ["light", "dark"] as const)
  for (const active of ["a1", "home"] as const)
    test(`a tool in the sidebar's place, ${active === "home" ? "desk" : "page"}, ${theme}`, async () => {
      document.documentElement.dataset.theme = theme;
      await page.viewport(1200, 800);
      const screen = await paint({ active });
      await settle();
      await screen.getByRole("button", { name: /^Tasks(,|$)/ }).click();
      await expect.poll(() => document.querySelector(".tool-panel")).not.toBeNull();
      await settle();
      await page.screenshot({
        path: `${shots}/tool-${active === "home" ? "desk" : "page"}-${theme}.png`,
      });
    });

for (const theme of ["light", "dark"] as const)
  test(`a tool's coming and going, caught mid-move, ${theme}`, async () => {
    document.documentElement.dataset.theme = theme;
    await page.viewport(1200, 800);
    const screen = await paint({ active: "home" });
    await settle();
    const tasks = screen.getByRole("button", { name: /^Tasks(,|$)/ });
    const between = () => new Promise((resolve) => setTimeout(resolve, 80));
    await tasks.click();
    await between();
    await page.screenshot({ path: `${shots}/tool-opening-${theme}.png` });
    await settle();
    // With a tool open the column holds Back in the tools' place.
    await screen.getByRole("button", { name: "Back", exact: true }).click();
    await between();
    await page.screenshot({ path: `${shots}/tool-closing-${theme}.png` });
    await settle();
    expect(document.querySelector(".tool-panel")).toBeNull();
  });

for (const theme of ["light", "dark"] as const)
  test(`icons only, ${theme}`, async () => {
    document.documentElement.dataset.theme = theme;
    await page.viewport(1200, 800);
    sidebar.setMode("compact");
    await paint({ active: "a1" });
    await settle();
    await page.screenshot({ path: `${shots}/icons-only-${theme}.png` });
  });

for (const theme of ["light", "dark"] as const)
  test(`the profile menu, ${theme}`, async () => {
    document.documentElement.dataset.theme = theme;
    await page.viewport(1200, 800);
    const screen = await paint({ active: "a1", kept: false });
    await settle();
    await screen.getByRole("button", { name: /^Tools/ }).click();
    await settle();
    await page.screenshot({ path: `${shots}/profile-menu-${theme}.png` });
  });

for (const theme of ["light", "dark"] as const)
  test(`what's new after the update, ${theme}`, async () => {
    document.documentElement.dataset.theme = theme;
    await page.viewport(1200, 800);
    await updates.init();
    await updateNotices.init();
    await paint({ active: "a1" });
    await expect.element(page.getByRole("dialog", { name: "What’s new in Zephium" })).toBeVisible();
    await settle();
    await page.screenshot({ path: `${shots}/whats-new-${theme}.png` });
    await page.getByRole("button", { name: "Show me" }).click();
    await expect.poll(() => document.querySelector(".whats-new")).toBeNull();
    updateNotices.dispose();
  });

for (const theme of ["light", "dark"] as const)
  test(`the voice island over a page, ${theme}`, async () => {
    document.documentElement.dataset.theme = theme;
    await page.viewport(1200, 800);
    await paint({ active: "a1" });
    await settle();
    emitNativeEvent("uiCommand", "work.dictate");
    await expect.poll(() => document.querySelector(".voice-island")).not.toBeNull();
    await expect.poll(() => voice.request).not.toBe("");
    const heard = { take: 9, request: voice.request, engine: "on_device" as const };
    emitNativeEvent("voiceChanged", {
      ...heard,
      phase: "listening",
      partial: "flights to lisbon in march",
      text: null,
      fault: null,
    });
    for (const level of [30, 62, 48, 71])
      emitNativeEvent("voiceLevels", { take: 9, request: voice.request, levels: [level] });
    await settle();
    await page.screenshot({ path: `${shots}/voice-island-${theme}.png` });
  });
