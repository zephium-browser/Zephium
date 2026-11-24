import "$styles/global.css";
import { afterEach, assert, beforeAll, beforeEach, expect, test, vi } from "vitest";
import { render } from "vitest-browser-svelte";
import { page, userEvent } from "vitest/browser";
import type {
  DeskAgentAskV1,
  DeskAgentIntentV1_Deserialize,
  DeskAgentRequestV1_Serialize as AgentRequest,
  DeskAgentResponseV1_Serialize,
  DeskIntentV1,
  DeskResponseV1,
  HomeDeskV1,
  ItemsState,
  SearchContext,
  SidebarNodeView,
  TabView,
  WorkEnvironmentSummary,
} from "$shared/ipc/bindings";
import { emitNativeEvent } from "$shared/testing/native-events";
import { revision, spaceFixture, tabFixture } from "$shared/testing/fixtures";
import { favicons } from "$domain/favicons";
import { deskAgents } from "$domain/desk-agents";
import { preferences } from "$domain/preferences";
import { surface } from "$domain/surface";
import { tabs } from "$domain/tabs";
import { uiCommands } from "$domain/ui-commands";
import { init as showing } from "$session/home-show.svelte";
import * as sidebar from "$session/sidebar-mode.svelte";
import * as motion from "$session/motion.svelte";
import * as fixture from "$shared/testing/home-scenes";
import { deskScene } from "$shared/testing/desk-scenes";
import { first, wireSearch } from "$shared/testing/home-wire";
import { picturedWire } from "$shared/testing/home-pictures";
import { cart, lisbon, standingDesks } from "$shared/testing/desk-agents";
import earlyAgentWire from "$shared/testing/fixtures/early-desk-agent-snapshots.json?raw";
import Shell from "../Shell.svelte";

const native = vi.hoisted(() => ({
  searches: [] as unknown[],
  desk: null as HomeDeskV1 | null,
  agentCall:
    vi.fn<(intent: DeskAgentIntentV1_Deserialize) => Promise<DeskAgentResponseV1_Serialize>>(),
  runCommand: vi.fn(),
  deskCall: vi.fn<(intent: DeskIntentV1) => Promise<DeskResponseV1>>(),
  search: vi.fn(async (_query: string, _context: SearchContext) => true),
  run: vi.fn(async () => ({ accepted: true, operation_id: null })),
  chromeModal: vi.fn(async (_open: boolean) => {}),
}));

vi.mock("$shared/platform", () => ({ IS_MAC: true, IS_WINDOWS: false }));
// A test page cannot serve the preview scheme: its pictures arrive as data addresses.
vi.mock("$domain/home/model", async (original) => ({
  ...(await original<Record<string, unknown>>()),
  fitPicture: (value: unknown) =>
    typeof value === "string" && value.startsWith("data:image/jpeg;base64,") ? value : null,
}));
vi.mock("../WorkWorkspace.svelte", async () => await import("./StageStub.svelte"));
vi.mock("$shared/ipc/bindings", async () => {
  const { mockBindings } = await import("$shared/testing/bindings");
  const { snapshot } = await import("$shared/testing/home-wire");
  const accepted = async () => ({ accepted: true, operation_id: null }) as never;
  return mockBindings({
    pagePermissionCardHost: async () => {},
    tabsBootstrap: async () => {},
    tabsActivate: accepted,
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
      data: { today: 0, last7Days: 0, days: [0, 0, 0, 0, 0, 0, 0] },
    }),
    deskCall: native.deskCall,
    deskAgentCall: native.agentCall,
    runCommand: native.runCommand,
    chromeModal: native.chromeModal,
    homeSnapshot: async () => ({ ...snapshot(native.searches as never), desk: native.desk }),
    homeOpenTarget: accepted,
    homeOpenResults: accepted,
    homeFocusSearch: accepted,
    homeForgetSearch: accepted,
    newtabSearchContext: async () => ({
      window_id: "window",
      profile_id: "profile-a",
      space_id: "space-a",
      session_id: "newtab:home:1",
      request_id: "",
    }),
    newtabSearch: native.search,
    newtabRun: native.run,
    newtabCancel: async () => true,
  });
});

beforeAll(async () => {
  motion.dispose();
  await showing();
});
beforeEach(() => {
  native.searches = [];
  native.desk = null;
  native.deskCall.mockReset();
  native.agentCall.mockReset().mockResolvedValue({ kind: "refused", refusal: "model" });
  native.runCommand.mockReset().mockResolvedValue({ accepted: true, operation_id: null });
  native.deskCall.mockResolvedValue({ kind: "error", error: "unavailable" });
  native.chromeModal.mockClear();
  native.search.mockClear();
  native.run.mockReset();
  icons = [];
});
afterEach(async () => {
  await deskAgents.connect(null);
  deskAgents.follow(null, null);
  preferences.dispose();
  delete document.documentElement.dataset.reduceMotion;
  sidebar.adoptMode("default");
  uiCommands.dispose();
  favicons.dispose();
  surface.dispose();
  tabs.dispose();
  document.documentElement.dataset.theme = "dark";
});

const PAYMENTS = { id: "q-payments", text: "stripe pricing", results: false };
const GRINDERS = { id: "q-grinders", text: "best espresso grinder for beginners", results: false };
const KEPT = ["mail", "calendar", "figma", "linear", "github"];

const TABS: TabView[] = [
  tabFixture({ id: "home", title: "New Tab", url: null, home: true }),
  tabFixture({ id: "mail", title: "Mail", url: "https://mail.example/" }),
  tabFixture({ id: "calendar", title: "Calendar", url: "https://calendar.example/" }),
  tabFixture({ id: "figma", title: "Figma", url: "https://figma.example/" }),
  tabFixture({ id: "linear", title: "Linear", url: "https://linear.example/" }),
  tabFixture({ id: "github", title: "GitHub", url: "https://github.example/" }),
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
    id: "tab-g1",
    title: "The best espresso grinders, tested",
    url: "https://seriouseats.example/",
    search: GRINDERS,
  }),
];

let projection = 500;
let icons: ReturnType<typeof picturedWire>["icons"] = [];
/** The searches native holds, with their pictures and icons in. */
function holding(wires: fixture.Wire[]) {
  const held = picturedWire(wires);
  native.searches = held.wires;
  icons = held.icons;
}
type WindowState = {
  active?: string;
  tabs?: TabView[];
  private?: boolean;
  selected?: string | null;
};

function publishItems(options: WindowState) {
  projection += 1;
  const all = (options.tabs ?? TABS).map((tab) => ({
    ...tab,
    projection_revision: revision(projection),
  }));
  const nodes: SidebarNodeView[] = all.map((tab) => ({
    id: tab.id,
    parent_id: null,
    section: KEPT.includes(tab.id) ? "favorites" : "today",
    kind: { type: "tab", tab_id: tab.id },
  }));
  const items: ItemsState = {
    projection_revision: revision(projection),
    profile: { id: "profile-a", name: "Personal", kind: options.private ? "incognito" : "default" },
    spaces: [spaceFixture("space-a", "Personal")],
    active_space_id: "space-a",
    nodes,
    tabs: all,
    active: options.active ?? "home",
    split_group: null,
    home: true,
  };
  const snapshot =
    options.selected === undefined ? items : { ...items, selected_desk_id: options.selected };
  emitNativeEvent("itemsChanged", snapshot);
}

async function open(options: WindowState = {}) {
  await surface.init();
  await uiCommands.init();
  await tabs.init();
  await favicons.init();
  emitNativeEvent("favicons", { surface: "chrome", profile_id: "profile-a", entries: icons });
  publishItems(options);
  return render(Shell);
}

const shots = "../../../../../target/desk-look";
const settle = () => new Promise((done) => setTimeout(done, 900));
const drawn = async () => {
  await expect
    .poll(() => document.querySelector('.desk[data-docked="true"] .field'))
    .not.toBeNull();
  await expect
    .poll(() => document.querySelectorAll(".home-canvas [data-canvas-stop]").length, {
      timeout: 10_000,
    })
    .toBeGreaterThan(2);
};
const snap = (name: string, theme: string, width: number) =>
  page.screenshot({ path: `${shots}/${name}-${theme}-${width}.png` });
/** The cards and labels standing in the field band, by id. */
const cutAtTop = () => {
  const canvas = document.querySelector<HTMLElement>(".home-canvas")!;
  const top = canvas.getBoundingClientRect().top;
  const band = Number.parseFloat(getComputedStyle(canvas).getPropertyValue("--home-top"));
  expect(band).toBeGreaterThan(0);
  return [...canvas.querySelectorAll(".svelte-flow__node:not(.svelte-flow__node-lines)")]
    .filter((node) => {
      const box = node.getBoundingClientRect();
      return box.height > 0 && box.top < top + band - 0.5 && box.bottom > top + 0.5;
    })
    .map((node) => node.getAttribute("data-id"));
};
const close = (screen: { unmount: () => void }) => {
  screen.unmount();
  tabs.dispose();
  surface.dispose();
  favicons.dispose();
};

const SIZES = [
  [1440, 900],
  [1100, 700],
] as const;

for (const theme of ["light", "dark"])
  for (const [width, height] of SIZES)
    test(`the desk, ${theme}, ${width}`, async () => {
      document.documentElement.dataset.theme = theme;
      document.documentElement.dataset.material = "none";
      await page.viewport(width, height);

      let screen = await open();
      await expect.poll(() => document.querySelector(".desk .day")).not.toBeNull();
      const sheet = document.querySelector(".desk > .sheet")!;
      const contour = () => getComputedStyle(sheet).clipPath.match(/"([^"]+)"/u)?.[1];
      await expect.poll(contour).toBeDefined();
      const clip = new Path2D(contour());
      const context = document.createElement("canvas").getContext("2d")!;
      const middle = sheet.getBoundingClientRect().width / 2;
      expect(context.isPointInPath(clip, middle, 26, "evenodd")).toBe(false);
      expect(context.isPointInPath(clip, middle, 54, "evenodd")).toBe(true);
      await settle();
      await snap("empty", theme, width);
      close(screen);

      // Unpictured, as a desk stands before native holds any picture or icon.
      native.searches = fixture.todayWire();
      icons = [];
      screen = await open();
      await drawn();
      await settle();
      expect(cutAtTop()).toEqual([]);
      await snap("bare", theme, width);
      close(screen);

      holding([fixture.compare(0)]);
      screen = await open();
      await drawn();
      await settle();
      await snap("compare", theme, width);
      close(screen);

      holding(fixture.todayWire());
      screen = await open();
      await drawn();
      await settle();
      expect(cutAtTop()).toEqual([]);
      await snap("search", theme, width);

      // The ground is the desk's: zoomed out, its dots move and thin with it.
      const before = document.querySelector<HTMLElement>(".svelte-flow__viewport")!.style.transform;
      const pane = document.querySelector<HTMLElement>(".home-canvas .svelte-flow__zoom")!;
      const box = pane.getBoundingClientRect();
      for (let step = 0; step < 4; step++)
        pane.dispatchEvent(
          new WheelEvent("wheel", {
            deltaY: 60,
            ctrlKey: true,
            clientX: box.left + box.width / 2,
            clientY: box.top + box.height / 2,
            bubbles: true,
            cancelable: true,
          }),
        );
      await expect
        .poll(() => document.querySelector<HTMLElement>(".svelte-flow__viewport")!.style.transform)
        .not.toBe(before);
      await settle();
      await snap("zoomed", theme, width);

      sidebar.setMode("compact");
      await settle();
      await snap("icons", theme, width);
      sidebar.setMode("hidden");
      await settle();
      await snap("hidden", theme, width);
      sidebar.setMode("default");
      close(screen);

      await open({ active: "tab-pricing" });
      await expect
        .poll(() => document.querySelector('[data-zephium-tab-id="tab-pricing"]'))
        .not.toBeNull();
      await settle();
      await snap("page", theme, width);
    }, 120_000);

const SHELF = "Desks in Personal";
const TOGGLE = "Desks in this Space";
const find = () => page.getByRole("searchbox", { name: "Find a desk" });
const deskRow = (name: string) => page.getByRole("button", { name: new RegExp(`^${name} `) });
const deskHead = (name: string) =>
  page.getByRole("list", { name: "Desk", exact: true }).getByRole("button", { name, exact: true });

function useShelf() {
  const scene = deskScene(undefined, undefined, { space: "space-a" });
  native.deskCall.mockImplementation(scene.call);
  return scene;
}

const deskHome = (summary: WorkEnvironmentSummary): HomeDeskV1 => {
  const desk = {
    id: summary.id,
    summary,
    pages: [],
    pictures_dropped: false,
    held: 0,
    unreadable: 0,
    assets: [],
  };
  return desk;
};

const changedHome = () =>
  emitNativeEvent("homeChanged", { profile: "profile-a", space: "space-a" });

test("New desk with no name becomes the desk in front after native creates it", async () => {
  const scene = useShelf();
  const list = () => scene.call({ kind: "list", after: null, limit: 32 });
  const initial = await list();
  assert(initial.kind === "listed" && initial.desks[0]);
  native.desk = deskHome(initial.desks[0]);
  native.deskCall.mockImplementation(async (intent) => {
    const reply = await scene.call(intent);
    if (intent.kind === "create" && reply.kind === "selected") {
      const updated = await list();
      assert(updated.kind === "listed");
      const created = updated.desks.find((desk) => desk.id === reply.id);
      assert(created);
      native.desk = deskHome(created);
      publishItems({ selected: created.id });
      changedHome();
    }
    return reply;
  });
  await open({ selected: initial.desks[0].id });
  const toggle = page.getByRole("button", { name: TOGGLE });
  await toggle.click();
  await page.getByRole("button", { name: "New desk", exact: true }).click();
  await expect.element(page.getByRole("group", { name: SHELF })).not.toBeInTheDocument();
  await expect.element(deskHead("Empty desk")).toBeVisible();
  expect(native.deskCall).toHaveBeenCalledWith({ kind: "create", title: "" });
  await toggle.click();
  await expect.element(deskRow("Empty desk").first()).toHaveAttribute("aria-current", "true");
});

test("the first saved search names the desk and its results survive opening and closing the shelf", async () => {
  const query = "louvre opening hours";
  const scene = deskScene([{ ago: 0 }, { title: "Older desk", ago: 1000 }], [], {
    space: "space-a",
  });
  const initial = await scene.call({ kind: "list", limit: 2, after: null });
  assert(initial.kind === "listed" && initial.desks[0] && initial.desks[1]);
  const [front, older] = [initial.desks[0], initial.desks[1]];
  const ordinary = tabFixture({ id: "ordinary", title: "Ordinary tab" });
  const results = tabFixture({ id: "results", title: "Search results", desk_id: front.id });
  native.desk = deskHome(front);
  let list = initial;
  native.deskCall.mockImplementation(async () => list);
  const afterSearch = { ...front, requests: [query], searches: 1, pages: 1, empty: false };
  native.run.mockImplementation(async () => {
    native.desk = deskHome(afterSearch);
    native.searches = [
      wireSearch({ id: "first-search", text: query, at: Date.now(), kind: "other" }),
    ];
    publishItems({ selected: front.id, tabs: [TABS[0]!, ordinary, results] });
    changedHome();
    return { accepted: true, operation_id: null };
  });
  await open({ selected: front.id, tabs: [TABS[0]!, ordinary] });
  const shelf = page.getByRole("group", { name: SHELF });
  await expect.element(deskHead("Empty desk")).toBeVisible();
  const field = page.getByRole("combobox", { name: "Search the web or enter an address" });
  await field.fill(query);
  await expect.poll(() => native.search.mock.calls.at(-1)?.[0]).toBe(query);
  const context = native.search.mock.calls.at(-1)![1];
  const result = {
    kind: "search",
    title: query,
    detail: "Google",
    icon: null,
    action: {
      type: "OpenUrl" as const,
      url: "https://www.google.com/search?q=louvre+opening+hours",
    },
  };
  emitNativeEvent("searchChanged", {
    context,
    query,
    results: [result],
    completion: null,
    pending: false,
  });
  await userEvent.keyboard("{Meta>}{Enter}{/Meta}");
  await expect.poll(() => native.run.mock.calls.length).toBe(1);
  await expect.element(deskHead(query)).toBeVisible();
  await expect.element(shelf).not.toBeInTheDocument();
  await expect
    .poll(() => document.querySelector(".desk")?.getAttribute("data-docked"))
    .toBe("true");
  await expect.element(page.getByRole("img", { name: "Zephium" })).not.toBeInTheDocument();

  // Even a lagging list selection must not determine whether the result is listed.
  list = { ...initial, desks: [afterSearch, older], selected: older.id };
  changedHome();
  const resultTab = page.getByRole("button", { name: "Search results", exact: true });
  await expect.element(resultTab).toBeVisible();
  await page.getByRole("button", { name: TOGGLE }).click();
  await expect.element(shelf).toBeVisible();
  await expect.element(deskRow(query)).toBeVisible();
  await expect.element(resultTab).toBeVisible();
  await userEvent.keyboard("{Escape}");
  await expect.element(shelf).not.toBeInTheDocument();
  await expect.element(resultTab).toBeVisible();
  await expect
    .element(page.getByRole("button", { name: "Ordinary tab", exact: true }))
    .toBeVisible();
});

test("uses the desk shelf by keyboard to find, rename, and ask again only on request", async () => {
  useShelf();
  await page.viewport(1440, 900);
  await open();
  await expect
    .element(page.getByRole("button", { name: "Lisbon in March", exact: true }))
    .toBeVisible();
  await expect
    .element(page.getByRole("combobox", { name: "Search the web or enter an address" }))
    .toHaveFocus();
  const toggle = page.getByRole("button", { name: TOGGLE });
  toggle.element().focus();
  await expect.element(toggle).toHaveFocus();
  await userEvent.keyboard("{Enter}");
  await expect.element(toggle).toHaveAttribute("aria-expanded", "true");
  await expect.element(find()).toHaveFocus();

  await userEvent.keyboard("hob");
  await expect
    .poll(() => native.deskCall.mock.calls.some(([intent]) => intent.kind === "find"))
    .toBe(true);
  const kitchen = deskRow("Kitchen");
  await expect.element(kitchen).toBeVisible();
  await userEvent.keyboard("{ArrowDown}");
  await expect.element(kitchen).toHaveFocus();
  await userEvent.keyboard("{F2}");
  const rename = page.getByRole("textbox", { name: "Name of this desk" });
  await expect.element(rename).toHaveFocus();
  await userEvent.keyboard("Kitchen planning");
  await userEvent.keyboard("{Enter}");
  await expect
    .poll(() =>
      native.deskCall.mock.calls.some(
        ([intent]) => intent.kind === "rename" && intent.title === "Kitchen planning",
      ),
    )
    .toBe(true);

  const renamed = deskRow("Kitchen planning");
  await expect.element(renamed).toBeVisible();
  renamed.element().focus();
  await expect.element(renamed).toHaveFocus();
  await userEvent.keyboard("{Delete}");
  const question = page.getByRole("group", { name: "Delete “Kitchen planning”?" });
  await expect.element(question).toBeVisible();
  await expect.element(question.getByRole("button", { name: "Keep" })).toHaveFocus();
  await userEvent.keyboard("{Escape}");
  await expect.element(question).not.toBeInTheDocument();
  expect(native.deskCall.mock.calls.filter(([intent]) => intent.kind === "delete")).toHaveLength(0);

  await expect.element(renamed).toHaveFocus();
  await userEvent.keyboard("{Delete}");
  await expect.element(question).toBeVisible();
  await expect.element(question.getByRole("button", { name: "Keep" })).toHaveFocus();
  await userEvent.keyboard(navigator.platform.includes("Mac") ? "{Alt>}{Tab}{/Alt}" : "{Tab}");
  await expect.element(question.getByRole("button", { name: "Delete desk" })).toHaveFocus();
  await userEvent.keyboard("{Enter}");
  await expect.element(renamed).not.toBeInTheDocument();
  const intents = native.deskCall.mock.calls.map(([intent]) => intent);
  expect(intents.filter((intent) => intent.kind === "confirm_delete")).toHaveLength(2);
  expect(intents.filter((intent) => intent.kind === "delete")).toEqual([
    { kind: "delete", id: expect.any(String), confirmation: "2" },
  ]);
});

test("shows held desks and keeps a running refusal distinct from a changed confirmation", async () => {
  const scene = useShelf();
  await open();
  await page.getByRole("button", { name: TOGGLE }).click();
  await page.getByRole("button", { name: "2 desks to sort out" }).click();
  await expect.element(page.getByText("Reading list", { exact: true })).toBeVisible();
  await expect.element(page.getByText("A desk without a name", { exact: true })).toBeVisible();
  expect(page.getByRole("button", { name: "Move here" }).elements()).toHaveLength(1);
  await page.getByRole("button", { name: "Back to desks" }).click();

  const desk = deskRow("Kitchen");
  await expect.element(desk).toBeVisible();
  desk.element().focus();
  await expect.element(desk).toHaveFocus();
  const question = page.getByRole("group", { name: "Delete “Kitchen”?" });
  const confirm = question.getByRole("button", { name: "Delete desk", exact: true });
  await userEvent.keyboard("{Delete}");
  scene.refuse("delete", "running");
  await confirm.click();
  await expect
    .element(page.getByText("Something on this desk is still working, so nothing was deleted."))
    .toBeVisible();
  expect(
    native.deskCall.mock.calls.filter(([intent]) => intent.kind === "confirm_delete"),
  ).toHaveLength(1);

  const retry = page.getByRole("button", { name: "Ask again" });
  await expect.element(retry).toHaveFocus();
  await retry.click();
  await expect.element(question).toBeVisible();
  expect(
    native.deskCall.mock.calls
      .map(([intent]) => intent.kind)
      .filter((kind) => kind === "confirm_delete" || kind === "delete"),
  ).toEqual(["confirm_delete", "delete", "confirm_delete"]);
  scene.refuse("delete", "conflict");
  await confirm.click();
  await expect
    .element(page.getByText("This desk changed after you asked, so nothing was deleted."))
    .toBeVisible();
  await expect.element(desk).toBeVisible();
});

test("draws the new desk snapshot and hides tabs from the desk left behind", async () => {
  const scene = useShelf();
  const roster = await scene.call({ kind: "list", after: null, limit: 2 });
  assert(roster.kind === "listed" && roster.selected && roster.desks[1]);
  const oldDesk = roster.selected;
  const newDesk = roster.desks[1].id;
  const wire = (id: string, text: string) =>
    wireSearch({ id, text, at: Date.now(), kind: "other" });
  const setDesk = (id: string) => {
    native.desk = { id, pages: [], pictures_dropped: false, held: 0, unreadable: 0, assets: [] };
    native.searches = id === oldDesk ? [wire("old", "Old search")] : [wire("new", "New search")];
  };
  setDesk(oldDesk);
  native.deskCall.mockImplementation(async (intent) => {
    const reply = await scene.call(intent);
    if (intent.kind === "open" && reply.kind === "selected") {
      setDesk(reply.id);
      publishItems({ selected: reply.id, tabs: deskTabs });
      emitNativeEvent("homeChanged", { profile: "profile-a", space: "space-a" });
    }
    return reply;
  });
  const deskTabs = [
    TABS[0]!,
    tabFixture({ id: "old", title: "Old tab", desk_id: oldDesk }),
    tabFixture({ id: "new", title: "New tab", desk_id: newDesk }),
    tabFixture({ id: "loose", title: "Ordinary tab" }),
  ];
  await open({ selected: oldDesk, tabs: deskTabs });
  const oldTab = page.getByRole("button", { name: "Old tab", exact: true });
  const newTab = page.getByRole("button", { name: "New tab", exact: true });
  const ordinaryTab = page.getByRole("button", { name: "Ordinary tab", exact: true });
  await expect.element(oldTab).toBeVisible();
  await expect.element(ordinaryTab).toBeVisible();
  await expect.poll(() => document.querySelector('[data-zephium-tab-id="new"]')).toBeNull();
  const oldSearch = page.getByText("Old search", { exact: true }).first();
  await expect.element(oldSearch).toBeVisible();
  await page.getByRole("button", { name: TOGGLE }).click();
  await deskRow("standing desk under 400").click();
  await expect.element(page.getByText("New search", { exact: true }).first()).toBeVisible();
  await expect.element(oldSearch).not.toBeInTheDocument();
  await expect.element(newTab).toBeVisible();
  await expect.element(ordinaryTab).toBeVisible();
  await expect.poll(() => document.querySelector('[data-zephium-tab-id="old"]')).toBeNull();
  expect(tabs.tabs().map((tab) => tab.id)).toEqual(["home", "old", "new", "loose"]);
});

test("private Home has no desk shelf and sends no desk commands", async () => {
  useShelf();
  await open({ private: true, tabs: [TABS[0]!] });
  await expect.element(page.getByRole("button", { name: "Desk", exact: true })).toBeVisible();
  await expect.element(page.getByRole("button", { name: TOGGLE })).not.toBeInTheDocument();
  await expect.element(page.getByRole("group", { name: SHELF })).not.toBeInTheDocument();
  expect(native.deskCall).not.toHaveBeenCalled();
});

for (const theme of ["light", "dark"])
  for (const width of [1100, 1440])
    test(`shelf and rail popover, ${theme}, ${width}`, async () => {
      useShelf();
      document.documentElement.dataset.theme = theme;
      document.documentElement.dataset.material = "none";
      await page.viewport(width, 850);
      await open();
      const toggle = page.getByRole("button", { name: TOGGLE });
      await toggle.click();
      await expect.element(deskRow("Lisbon in March")).toBeVisible();
      await snap("desk-shelf", theme, width);
      await userEvent.keyboard("{Escape}");

      sidebar.adoptMode("compact");
      await expect.element(page.getByRole("group", { name: SHELF })).not.toBeInTheDocument();
      await toggle.click();
      await expect.element(find()).toHaveFocus();
      const panel = document.querySelector<HTMLElement>("[popover]:popover-open")!;
      const anchor = (await toggle.element()).getBoundingClientRect();
      expect(panel.getBoundingClientRect().left).toBeGreaterThanOrEqual(anchor.right);
      await expect.poll(() => native.chromeModal.mock.calls).toContainEqual([true]);
      await snap("desk-rail", theme, width);
      await userEvent.keyboard("{Escape}");
      await expect.element(toggle).toHaveFocus();
      await expect.element(page.getByRole("group", { name: SHELF })).not.toBeInTheDocument();
      await expect.poll(() => native.chromeModal.mock.calls).toContainEqual([false]);
    });

test("native menu intents open the shelf and create a desk once", async () => {
  useShelf();
  await open();
  emitNativeEvent("uiCommand", "desk.switch");
  await expect.element(page.getByRole("group", { name: SHELF })).toBeVisible();
  await userEvent.keyboard("{Escape}");

  sidebar.adoptMode("compact");
  emitNativeEvent("uiCommand", "desk.new");
  await expect
    .poll(() => native.deskCall.mock.calls.filter(([intent]) => intent.kind === "create"))
    .toEqual([[{ kind: "create", title: "" }]]);
  await expect.element(page.getByRole("group", { name: SHELF })).not.toBeInTheDocument();
  sidebar.adoptMode("default");
  await expect.element(page.getByRole("button", { name: "Empty desk", exact: true })).toBeVisible();
  expect(native.deskCall.mock.calls.filter(([intent]) => intent.kind === "create")).toHaveLength(1);
});

function offerAgent(requests: AgentRequest[] = []) {
  useShelf();
  let visible = requests;
  let running = 0;
  let selected = "";
  const call = vi
    .fn<(intent: DeskAgentIntentV1_Deserialize) => Promise<DeskAgentResponseV1_Serialize>>()
    .mockResolvedValue({ kind: "applied" });
  const read = vi.fn<(desk: string) => Promise<DeskAgentResponseV1_Serialize>>(async (desk) => ({
    kind: "snapshot",
    snapshot: { desk, requests: visible, elsewhere: [], running, omitted: 0, unreadable: 0 },
  }));
  native.agentCall.mockImplementation((intent) => {
    selected = intent.desk;
    return intent.kind === "read" ? read(intent.desk) : call(intent);
  });
  return {
    read,
    call,
    show(requests: AgentRequest[], active = 0) {
      visible = requests;
      running = active;
      emitNativeEvent("deskAgentsChanged", { desk: selected });
    },
  };
}

const searchField = () =>
  page.getByRole("combobox", { name: "Search the web or enter an address" });
const agentToggle = () => page.getByRole("button", { name: "Ask the agent", exact: true });
const agentStop = (id: string) =>
  document.querySelector<HTMLElement>(`[data-canvas-stop="${CSS.escape(id)}"]`);
const markCount = () => document.querySelectorAll(".desk .field svg.agent-mark").length;

const earlySnapshots: Extract<DeskAgentResponseV1_Serialize, { kind: "snapshot" }>[] =
  JSON.parse(earlyAgentWire);

for (const theme of ["light", "dark"])
  for (const width of [1152, 1440])
    test(`admission keeps the live request and earlier search painted, ${theme}, ${width}`, async () => {
      const at = new Date().setHours(12, 0, 0, 0);
      const earlier = "louvre opening hours";
      const request = earlySnapshots[0]!.snapshot.requests[0]!;
      holding([
        wireSearch({
          id: "earlier-search",
          text: earlier,
          at: at - 60_000,
          changes: [first(1, null)],
        }),
      ]);
      const agent = offerAgent();
      agent.call.mockResolvedValue({ kind: "admitted", request: request.id });
      document.documentElement.dataset.theme = theme;
      await page.viewport(width, 770);
      await open();
      await expect.element(page.getByText(earlier, { exact: true })).toBeVisible();
      await expect.element(agentToggle()).toHaveAttribute("aria-pressed", "false");
      await agentToggle().click();
      const input = page.getByRole("combobox", { name: "Ask the agent" });
      await input.fill(request.text);
      await userEvent.keyboard("{Enter}");
      await expect.element(input).toHaveValue("");
      await expect.element(input).toHaveFocus();
      await expect.element(agentToggle()).toHaveAttribute("aria-pressed", "true");
      await expect.element(page.getByText(request.text, { exact: true })).not.toBeInTheDocument();

      const drawable = (node: HTMLElement | null) => {
        const canvas = node?.closest(".home-canvas");
        const viewport = node?.closest(".svelte-flow__viewport");
        if (!node || !canvas || !viewport) return false;
        const rect = node.getBoundingClientRect();
        const room = canvas.getBoundingClientRect();
        const { a, d, e, f } = new DOMMatrixReadOnly(getComputedStyle(viewport).transform);
        if (![rect.x, rect.y, rect.width, rect.height, a, d, e, f].every(Number.isFinite))
          return false;
        if (rect.width <= 0 || rect.height <= 0 || a <= 0 || d <= 0) return false;
        if (
          rect.bottom <= room.top ||
          rect.top >= room.bottom ||
          rect.right <= room.left ||
          rect.left >= room.right
        )
          return false;
        for (let parent: HTMLElement | null = node; parent; parent = parent.parentElement) {
          const style = getComputedStyle(parent);
          if (style.visibility !== "visible" || Number(style.opacity) === 0) return false;
          if (parent.matches(".desk")) break;
        }
        return true;
      };
      for (const [phase, { snapshot }] of earlySnapshots.entries()) {
        const requests = snapshot.requests.map((one) => ({ ...one, at }));
        agent.show(requests, snapshot.running);
        await expect.element(page.getByText(request.text, { exact: true })).toBeVisible();
        await expect
          .poll(() => agentStop(`g:${request.id}`)?.getAttribute("aria-label"))
          .toBe(`Asked the agent: ${request.text}. ${phase === 0 ? "Starting" : "Working"}`);
        await expect.poll(() => drawable(agentStop(`g:${request.id}`))).toBe(true);
        await expect.poll(() => drawable(agentStop("s:earlier-search"))).toBe(true);
        const part = requests[0]?.parts[0];
        if (part) {
          await expect.poll(() => drawable(agentStop(`gp:${request.id}/${part.id}`))).toBe(true);
          const visit = part.visits[0];
          if (visit)
            await expect.poll(() => drawable(agentStop(`gv:${request.id}/${visit.id}`))).toBe(true);
        }
        await settle();
        await snap(`agent-admission-${phase}`, theme, width);
      }
    });

test("Tab moves the field's one mark between the toggle and the agent input", async () => {
  offerAgent();
  await open();
  const field = searchField();
  await expect.element(agentToggle()).toHaveAttribute("aria-pressed", "false");
  await expect.poll(() => agentToggle().element().querySelector("svg.agent-mark")).not.toBeNull();
  await field.click();
  await userEvent.keyboard("{Tab}");
  const ask = page.getByRole("combobox", { name: "Ask the agent" });
  await expect.element(ask).toHaveFocus();
  await expect.element(ask).toHaveAttribute("placeholder", "Ask the agent to do it for you");
  await expect.element(agentToggle()).toHaveAttribute("aria-pressed", "true");
  await expect.poll(markCount).toBe(1);
  await expect
    .poll(() => document.querySelector(".desk .agent-lead svg.agent-mark"))
    .not.toBeNull();
  expect(agentToggle().element().querySelector("svg.agent-mark")).toBeNull();

  await userEvent.keyboard("{Tab}");
  await expect.element(field).toHaveFocus();
  await expect.element(agentToggle()).toHaveAttribute("aria-pressed", "false");
  await expect.poll(markCount).toBe(1);
  await userEvent.keyboard("{Tab}{Escape}");
  await expect.element(field).toHaveFocus();
  await expect.element(agentToggle()).toHaveAttribute("aria-pressed", "false");
});

test("a connected port offers no agent choice or read in a private window", async () => {
  const agent = offerAgent([cart()]);
  await open({ private: true, tabs: [TABS[0]!] });
  await expect.element(searchField()).toBeVisible();
  await expect.element(agentToggle()).not.toBeInTheDocument();
  await expect.poll(markCount).toBe(0);
  expect(agent.read).not.toHaveBeenCalled();
});

test("switching AI off removes the agent choice and returns the field to search", async () => {
  await preferences.init();
  const agent = offerAgent();
  await open();
  await expect.element(agentToggle()).toHaveAttribute("aria-pressed", "false");
  await searchField().click();
  await userEvent.keyboard("{Tab}");
  await expect.element(agentToggle()).toHaveAttribute("aria-pressed", "true");
  agent.read.mockResolvedValue({ kind: "refused", refusal: "ai_off" });
  emitNativeEvent("uiCommand", "preference.ai.enabled=false");
  await expect.poll(preferences.aiEnabled).toBe(false);
  await expect.element(agentToggle()).not.toBeInTheDocument();
  await expect.element(searchField()).toHaveFocus();
  await expect.poll(markCount).toBe(0);
});

const ASK_RECORDS = {
  allowed: "You allowed it",
  denied: "You said no, so it wasn’t done",
  expired: "No answer came, so it wasn’t done",
} as const;

test.each(["allowed", "denied", "expired"] as const)(
  "an ask presents its details and turns into a quiet %s record",
  async (state) => {
    const waiting = cart();
    const headline = "<b>Review checkout</b>";
    const ask: DeskAgentAskV1 = {
      ...waiting.asks[0]!,
      headline,
      exact: "<img src=x>\nDelivery Thursday",
      at: 1,
      of: 3,
      facts: Array.from({ length: 6 }, (_, at) => ({
        label: `Fact ${at + 1}`,
        value: `Value ${at + 1}`,
      })),
      choices: ["deny", "allow"],
    };
    const agent = offerAgent([{ ...waiting, asks: [ask] }]);
    await page.viewport(1440, 900);
    await open();

    const sheet = page.getByRole("group", { name: `The agent asks: ${headline}` });
    await expect.element(sheet).toBeVisible();
    await expect.element(sheet.getByText(headline, { exact: true })).toBeVisible();
    expect(sheet.element().querySelector(".exact pre")?.textContent).toBe(ask.exact);
    expect(sheet.element().querySelector("img, b")).toBeNull();
    await expect.element(sheet.getByText("1 of 3", { exact: true })).toBeVisible();
    expect(sheet.element().querySelectorAll("dt")).toHaveLength(6);
    const host = sheet.element().querySelector<HTMLSpanElement>(".host");
    assert(host);
    await expect.element(host).toBeVisible();
    expect(host.lastChild?.nodeValue).toBe("amazon.com");
    await expect.element(page.getByText("Needs you", { exact: true })).toHaveLength(1);
    const deny = sheet.getByRole("button", { name: "Deny" });
    const allow = sheet.getByRole("button", { name: "Allow", exact: true });
    await expect.element(sheet.getByRole("button", { name: /allow on/iu })).not.toBeInTheDocument();
    expect(getComputedStyle(allow.element()).backgroundColor).not.toBe(
      getComputedStyle(deny.element()).backgroundColor,
    );

    if (state !== "expired") {
      const field = searchField();
      await field.click();
      await expect.element(field).toHaveFocus();
      await userEvent.keyboard("{ArrowDown}");
      await expect.element(deny).toHaveFocus();
      if (state === "allowed") {
        await userEvent.keyboard("{ArrowRight}");
        await expect.element(allow).toHaveFocus();
      }
      await userEvent.keyboard("{Enter}");
      await expect.element(sheet).toHaveAttribute("aria-busy", "true");
      for (const button of [deny, allow]) await expect.element(button).toBeDisabled();
      expect(agent.call).toHaveBeenCalledExactlyOnceWith({
        kind: "answer",
        request: waiting.id,
        ask: ask.id,
        choice: state === "allowed" ? "allow" : "deny",
        option: null,
        command: expect.any(String),
        desk: expect.any(String),
      });
    }
    const settled = cart(state);
    agent.show([{ ...settled, asks: [{ ...ask, state, choices: [] }] }]);
    await expect.element(sheet).not.toBeInTheDocument();
    await expect.element(page.getByText(ASK_RECORDS[state], { exact: true })).toBeVisible();
    await expect.element(allow).not.toBeInTheDocument();
    expect(agent.call).toHaveBeenCalledTimes(state === "expired" ? 0 : 1);
  },
);

test("the live cable and words stay still with reduced motion as work arrives", async () => {
  const agent = offerAgent([lisbon(7)]);
  await page.viewport(1440, 900);
  await open();
  const root = document.documentElement;
  const paths = () => [...document.querySelectorAll<SVGPathElement>(".home-canvas .lines .band")];
  await expect.poll(() => paths().length).toBeGreaterThan(1);
  await expect
    .poll(() => paths().some((path) => getComputedStyle(path).animationName !== "none"))
    .toBe(true);
  root.dataset.reduceMotion = "true";
  await expect
    .poll(() =>
      paths().every(
        (path) =>
          getComputedStyle(path).animationName === "none" &&
          getComputedStyle(path).strokeDasharray === "none",
      ),
    )
    .toBe(true);
  await expect
    .poll(() => document.querySelector(".home-canvas .request .shimmer[data-still]"))
    .not.toBeNull();

  const positions = () =>
    new Map(
      Array.from(document.querySelectorAll<HTMLElement>(".home-canvas .svelte-flow__node")).flatMap(
        (node) =>
          node.dataset.id && /^g[pv]?:a-lisbon/u.test(node.dataset.id)
            ? [[node.dataset.id, node.style.transform]]
            : [],
      ),
    );
  const before = positions();
  expect(before.size).toBeGreaterThan(3);
  agent.show([lisbon(8)]);
  await expect
    .element(page.getByText("Viva Viagem card · €6.80/day", { exact: true }))
    .toBeInTheDocument();
  for (const [id, transform] of before) expect(positions().get(id), id).toBe(transform);
});

test("keyboard opens a selected part's detail beside the drawn work and Escape dismisses it", async () => {
  const request = standingDesks();
  const first = request.parts[0]!;
  const hostile = "<img src=x> Part";
  offerAgent([{ ...request, parts: [{ ...first, title: hostile }, ...request.parts.slice(1)] }]);
  document.documentElement.dataset.reduceMotion = "true";
  await page.viewport(1920, 1050);
  await open();
  const selected = () => agentStop(`gp:${request.id}/${first.id}`);
  await expect.poll(selected).not.toBeNull();
  selected()?.focus({ preventScroll: true });
  await userEvent.keyboard("{Enter}");
  const detail = page.getByRole("region", { name: hostile });
  await expect.element(detail).toBeVisible();
  await expect.element(detail.getByText(hostile, { exact: true })).toBeVisible();
  expect(detail.element().querySelector("img")).toBeNull();
  expect(getComputedStyle(detail.element()).animationName).toBe("none");

  const noCover = (left: Element, right: Element) => {
    const a = left.getBoundingClientRect();
    const b = right.getBoundingClientRect();
    return a.right <= b.left || a.left >= b.right || a.bottom <= b.top || a.top >= b.bottom;
  };
  await expect.poll(() => noCover(detail.element(), selected()!)).toBe(true);
  await expect.poll(() => noCover(detail.element(), agentStop(`g:${request.id}`)!)).toBe(true);
  for (const visit of [first.visits[0]!, first.visits[1]!, first.visits.at(-1)!])
    await expect
      .poll(() => noCover(detail.element(), agentStop(`gv:${request.id}/${visit.id}`)!))
      .toBe(true);
  await userEvent.keyboard("{Escape}");
  await expect.element(detail).not.toBeInTheDocument();
});

test("opening a folded request by keyboard moves focus to its reply and folds the request in front", async () => {
  const front = lisbon(7);
  const earlier = { ...standingDesks(), at: (front.at ?? Date.now()) - 60_000 };
  offerAgent([front, earlier]);
  document.documentElement.dataset.reduceMotion = "true";
  await page.viewport(1440, 900);
  await open();
  const folded = () => agentStop(`g:${earlier.id}`);
  await expect
    .poll(() => folded()?.closest(".svelte-flow__node-agentFolded") ?? null)
    .not.toBeNull();
  expect(agentStop(`gr:${earlier.id}`)).toBeNull();
  folded()?.focus({ preventScroll: true });
  await userEvent.keyboard("{Enter}");
  await expect
    .poll(() => document.activeElement?.getAttribute("data-canvas-stop"))
    .toBe(`gr:${earlier.id}`);
  await expect
    .poll(() => agentStop(`g:${front.id}`)?.closest(".svelte-flow__node-agentFolded") ?? null)
    .not.toBeNull();
  await expect
    .poll(() => agentStop(`g:${front.id}`)?.querySelector(".shimmer") ?? null)
    .not.toBeNull();
});

for (const theme of ["light", "dark"])
  for (const [width, height] of SIZES)
    test(`the desk Picks face uses tint only in ${theme} at ${width}`, async () => {
      const made = standingDesks();
      const picks = made.made.find((item) => item.kind === "picks")!;
      offerAgent([made]);
      document.documentElement.dataset.theme = theme;
      document.documentElement.dataset.reduceMotion = "true";
      await page.viewport(width, height);
      await open();
      const card = () => agentStop(`gm:${made.id}/${picks.id}`);
      const best = () => card()?.querySelector(".pick.best") ?? null;
      await expect.poll(best).not.toBeNull();
      const other = card()?.querySelector(".pick:not(.best)");
      const sheet = () => card()!.querySelector(".sheet")!;
      const base = () => getComputedStyle(sheet());
      const background = base().backgroundColor;
      const shadow = base().boxShadow;
      card()?.click();
      await expect.poll(() => card()?.getAttribute("aria-pressed")).toBe("true");
      expect(base().backgroundColor).not.toBe(background);
      expect(base().boxShadow).toBe(shadow);
      const style = getComputedStyle(best()!);
      expect(style.backgroundColor).not.toBe(getComputedStyle(other!).backgroundColor);
      expect(style.borderTopWidth).toBe("0px");
      expect(style.outlineStyle).toBe("none");
      expect(style.boxShadow).toBe("none");
      await snap("picks-tint", theme, width);
    });

test("a file approval shows a zero-length operand and a late answer becomes expired", async () => {
  const waiting = cart();
  const ask = { ...waiting.asks[0]!, headline: "Write to note.txt", exact: "", host: "" };
  const agent = offerAgent([{ ...waiting, asks: [ask] }]);
  agent.call.mockResolvedValue({ kind: "refused", refusal: "expired" });
  await open();
  const sheet = page.getByRole("group", { name: "The agent asks: Write to note.txt" });
  await expect.element(sheet.getByText("Exact text")).toBeVisible();
  expect(sheet.element().querySelector("pre")?.textContent).toBe("");
  await sheet.getByRole("button", { name: "Allow", exact: true }).click();
  await expect.element(page.getByText(ASK_RECORDS.expired, { exact: true })).toBeVisible();
  await expect.element(sheet).not.toBeInTheDocument();
});

test("a null file operand has no exact-text field", async () => {
  const waiting = cart();
  offerAgent([waiting]);
  await open();
  const sheet = page.getByRole("group", { name: `The agent asks: ${waiting.asks[0]!.headline}` });
  await expect.element(sheet.getByRole("button", { name: "Allow", exact: true })).toBeVisible();
  expect(sheet.element().querySelector("pre")).toBeNull();
});

test("a free question shows the whole prompt and sends the chosen native index", async () => {
  const waiting = cart();
  const headline = "Which wording should the note use?\n".repeat(12) + "Read this final line.";
  const ask: DeskAgentAskV1 = {
    ...waiting.asks[0]!,
    headline,
    facts: [],
    host: "",
    choices: ["deny"],
    options: [
      { index: 0, label: "First" },
      { index: 3, label: "<b>Keep this wording</b>" },
    ],
  };
  const agent = offerAgent([{ ...waiting, asks: [ask] }]);
  await open();
  const option = page.getByRole("button", { name: "<b>Keep this wording</b>", exact: true });
  await expect.element(option).toBeVisible();
  const sheet = option.element().closest(".ask");
  expect(sheet?.querySelector(".headline")?.textContent).toBe(headline);
  expect(sheet?.querySelector("b")).toBeNull();
  await option.click();
  expect(agent.call).toHaveBeenCalledExactlyOnceWith({
    kind: "answer",
    desk: expect.any(String),
    request: waiting.id,
    ask: ask.id,
    choice: null,
    option: 3,
    command: expect.any(String),
  });
  await expect
    .element(page.getByRole("button", { name: "Allow", exact: true }))
    .not.toBeInTheDocument();
});

test("Review opens Work on the exact request, execution, and step without answering on the desk", async () => {
  const waiting = cart("decide_elsewhere");
  const target = waiting.asks[0]!.elsewhere!;
  const agent = offerAgent([waiting]);
  native.runCommand.mockImplementation(async (command) => {
    if (command === "browser.work") emitNativeEvent("uiCommand", "browser.work");
    return { accepted: true, operation_id: null };
  });
  await open();
  const sheet = page.getByRole("group", { name: `The agent asks: ${waiting.asks[0]!.headline}` });
  await expect.element(sheet.getByText("This needs a closer look")).toBeVisible();
  await expect.element(sheet.getByText(waiting.asks[0]!.asked_by)).toBeVisible();
  await expect
    .element(sheet.getByRole("button", { name: "Allow", exact: true }))
    .not.toBeInTheDocument();
  await expect.element(sheet.getByRole("button", { name: "Deny" })).toBeVisible();
  await sheet.getByRole("button", { name: "Review", exact: true }).click();
  await expect
    .poll(() => document.querySelector<HTMLElement>("[data-work-stage-stub]")?.dataset.reviewStep)
    .toBe(target.step);
  const stage = document.querySelector<HTMLElement>("[data-work-stage-stub]")!;
  expect(stage.dataset.reviewWork).toBe(target.work);
  expect(stage.dataset.reviewExecution).toBe(target.execution);
  expect(native.runCommand).toHaveBeenCalledWith("browser.work");
  expect(agent.call).not.toHaveBeenCalled();
});

test("a request for Work can only be denied when Work is off", async () => {
  await preferences.init();
  emitNativeEvent("uiCommand", "preference.work.enabled=false");
  await expect.poll(() => preferences.enabled("work")).toBe(false);
  offerAgent([cart("decide_elsewhere")]);
  await open();
  const sheet = page.getByRole("group", { name: /the agent asks/iu });
  await expect.element(sheet.getByText("You can only deny this request here.")).toBeVisible();
  await expect
    .element(sheet.getByRole("button", { name: "Review", exact: true }))
    .not.toBeInTheDocument();
  await expect
    .element(sheet.getByRole("button", { name: "Allow", exact: true }))
    .not.toBeInTheDocument();
  await expect.element(sheet.getByRole("button", { name: "Deny" })).toBeVisible();
});

test("keeps a size-withheld artifact on the desk and uses the scoped detail read on open", async () => {
  const request = standingDesks();
  const artifact = request.made[0]!;
  const agent = offerAgent([
    {
      ...request,
      made: [{ ...artifact, data: null, withheld: "size", summary: "Compare three prices." }],
    },
  ]);
  let finish = (_reply: DeskAgentResponseV1_Serialize) => {};
  agent.call.mockImplementation(() => new Promise((resolve) => (finish = resolve)));
  await page.viewport(1440, 900);
  await open();
  const face = page.getByRole("button", { name: `${artifact.title}. Table`, exact: true });
  await expect.element(face.getByText("Compare three prices.")).toBeVisible();
  expect(agent.call).not.toHaveBeenCalled();
  await face.dblClick();
  const sheet = page.getByRole("dialog", { name: artifact.title });
  await expect.element(sheet.getByText("Opening what the agent made…")).toBeVisible();
  expect(agent.call).toHaveBeenCalledExactlyOnceWith({
    kind: "read_artifact",
    desk: expect.any(String),
    request: request.id,
    execution: artifact.execution,
    artifact: artifact.id,
  });
  finish({ kind: "artifact", data: artifact.data! });
  await expect.element(sheet.getByRole("table")).toBeVisible();
});

test("an unavailable artifact opens with an explanation, without loading detail", async () => {
  const request = standingDesks();
  const artifact = request.made[0]!;
  const agent = offerAgent([
    { ...request, made: [{ ...artifact, data: null, withheld: "unavailable" }] },
  ]);
  await page.viewport(1440, 900);
  await open();
  await page.getByRole("button", { name: `${artifact.title}. Table`, exact: true }).dblClick();
  await expect
    .element(
      page.getByRole("dialog", { name: artifact.title }).getByText("This can’t be shown here."),
    )
    .toBeVisible();
  expect(agent.call).not.toHaveBeenCalled();
});

for (const theme of ["light", "dark"])
  for (const [width, height] of SIZES)
    test(`the exact request sheet at ${width} in ${theme}`, async () => {
      const waiting = cart();
      const ask = {
        ...waiting.asks[0]!,
        headline: "Write to note.txt",
        exact: "A line to keep exactly.\n  Followed by an indented line.",
        facts: [{ label: "File", value: "Documents/notes/note.txt" }],
        host: "",
      };
      offerAgent([{ ...waiting, asks: [ask] }]);
      document.documentElement.dataset.theme = theme;
      document.documentElement.dataset.reduceMotion = "true";
      await page.viewport(width, height);
      await open();
      const sheet = page.getByRole("group", { name: "The agent asks: Write to note.txt" });
      await expect.element(sheet.getByRole("button", { name: "Allow" })).toBeVisible();
      expect(sheet.element().querySelector("pre")?.textContent).toBe(ask.exact);
      await snap("agent-file-ask", theme, width);
    });
