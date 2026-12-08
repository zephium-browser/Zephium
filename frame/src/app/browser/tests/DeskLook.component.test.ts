import "$styles/global.css";
import { afterEach, assert, beforeAll, beforeEach, expect, test, vi } from "vitest";
import { render } from "vitest-browser-svelte";
import { page, userEvent } from "vitest/browser";
import type {
  DeskAgentIntentV1_Deserialize,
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
import * as toolHost from "$session/tools.svelte";
import * as fixture from "$shared/testing/home-scenes";
import { deskScene } from "$shared/testing/desk-scenes";
import { wireSearch } from "$shared/testing/home-wire";
import { picturedWire } from "$shared/testing/home-pictures";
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
  inboxCall: vi.fn(),
}));

vi.mock("$shared/platform", () => ({ IS_MAC: true, IS_WINDOWS: false }));
// A test page cannot serve the preview scheme: its pictures arrive as data addresses.
vi.mock("$domain/home/model", async (original) => ({
  ...(await original<Record<string, unknown>>()),
  fitPicture: (value: unknown) =>
    typeof value === "string" && value.startsWith("data:image/jpeg;base64,") ? value : null,
}));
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
    inboxCall: native.inboxCall,
    runCommand: native.runCommand,
    chromeModal: native.chromeModal,
    homeSnapshot: async () => ({ ...snapshot(native.searches as never), desk: native.desk }),
    workCall: async (profile, call) => {
      if (call.kind === "environment" && call.request.kind === "read_selected") {
        return {
          version: 1,
          profile,
          reply: {
            kind: "environment",
            reply: {
              kind: "snapshot",
              snapshot: {
                version: 1,
                id: call.request.id,
                profile,
                space: "space-a",
                title: "",
                lifecycle: "active",
                revision: "1",
                elements: [],
                areas: [],
                view: { revision: "1", x: 60, y: 120, zoom_milli: 1000, placements: [] },
              },
            },
          },
        };
      }
      if (call.kind === "environment" && call.request.kind === "composer_read")
        return {
          version: 1,
          profile,
          reply: {
            kind: "environment",
            reply: {
              kind: "composer",
              draft: { profile, space: call.request.space, text: "", revision: "1" },
            },
          },
        };
      return { version: 1, profile, reply: { kind: "error", error: "not_found" } };
    },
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
  native.inboxCall.mockReset().mockResolvedValue(inboxCounts(0, 0));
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
      await expect.poll(() => document.querySelector(".desk .rest time")).not.toBeNull();
      const sheet = document.querySelector(".desk > .sheet")!;
      const contour = () => getComputedStyle(sheet).clipPath.match(/"([^"]+)"/u)?.[1];
      await expect.poll(contour).toBeDefined();
      const context = document.createElement("canvas").getContext("2d")!;
      const middle = sheet.getBoundingClientRect().width / 2;
      // A desk drawn at once arrives with its field's notch still settling.
      await expect
        .poll(() => context.isPointInPath(new Path2D(contour()), middle, 100, "evenodd"))
        .toBe(true);
      const clip = new Path2D(contour());
      // The notch the field stands in, and under its middle the dock hanging from it,
      // folded or opened into its strip as the field takes the keyboard.
      expect(context.isPointInPath(clip, middle, 26, "evenodd")).toBe(false);
      expect(context.isPointInPath(clip, middle - 200, 40, "evenodd")).toBe(false);
      expect(context.isPointInPath(clip, middle, 76, "evenodd")).toBe(false);
      expect(context.isPointInPath(clip, middle, 100, "evenodd")).toBe(true);
      expect(context.isPointInPath(clip, middle - 270, 54, "evenodd")).toBe(true);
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
// A desk never named reads "Untitled desk", never its Space's name, since e14f7a122.
const UNNAMED = "Untitled desk";
const find = () => page.getByRole("searchbox", { name: "Find a desk" });
const deskRow = (name: string) =>
  page
    .getByRole("region", { name: "Desks", exact: true })
    .getByRole("button", { name, exact: true })
    .first();
/** The left side top to bottom: each desk by its fold, its pages under it, then loose pages. */
const leftSide = () =>
  [...document.querySelectorAll<HTMLElement>(".desks .fold, .pages-head, [data-zephium-tab-id]")]
    .map((node) =>
      node.dataset.zephiumTabId
        ? `tab:${node.dataset.zephiumTabId}`
        : (node.getAttribute("aria-label") ?? node.textContent?.trim()),
    )
    .filter((entry) => entry !== "tab:home");
const shown = (id: string) =>
  document.querySelector<HTMLElement>(`[data-zephium-tab-id="${id}"]`)?.checkVisibility();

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
  await expect.element(deskRow(initial.desks[0].title)).toHaveAttribute("aria-current", "page");
  await page.getByRole("button", { name: "New desk", exact: true }).click();
  await expect.element(deskRow(UNNAMED)).toHaveAttribute("aria-current", "page");
  expect(native.deskCall).toHaveBeenCalledWith({ kind: "create", title: "" });
});

test("the first saved search names the desk and its results stay while the list lags", async () => {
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
  await expect.element(deskRow(UNNAMED)).toBeVisible();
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
  // ⌘Enter hands the words to the agent; ⌘ on the row is the plain results page.
  await page.getByRole("option", { name: new RegExp(query, "u") }).click({ modifiers: ["Meta"] });
  await expect.poll(() => native.run.mock.calls.length).toBe(1);
  await expect.element(deskRow(query)).toHaveAttribute("aria-current", "page");
  await expect
    .poll(() => document.querySelector(".desk")?.getAttribute("data-docked"))
    .toBe("true");
  await expect.element(page.getByRole("img", { name: "Zephium" })).not.toBeInTheDocument();

  // Even a lagging list selection must not determine whether the result is listed.
  list = { ...initial, desks: [afterSearch, older], selected: older.id };
  changedHome();
  const resultTab = page.getByRole("button", { name: "Search results", exact: true });
  await expect.element(resultTab).toBeVisible();
  await expect.element(deskRow(query)).toHaveAttribute("aria-current", "page");
  await expect.element(deskRow("Older desk")).toBeVisible();
  await expect
    .element(page.getByRole("button", { name: "Ordinary tab", exact: true }))
    .toBeVisible();
});

test("renames and deletes a desk in the left side by keyboard, asking again only on request", async () => {
  useShelf();
  await page.viewport(1440, 900);
  await open();
  await expect.element(deskRow("Lisbon in March")).toBeVisible();
  await expect
    .element(page.getByRole("combobox", { name: "Search the web or enter an address" }))
    .toHaveFocus();
  const kitchen = deskRow("Kitchen");
  kitchen.element().focus();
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

test("draws the new desk snapshot and keeps every desk's pages under their desk", async () => {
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
  // Only the desk in front opens into its tree; another is one row, its pages kept out of
  // sight under it (4badc8ce6).
  await expect.element(deskRow("standing desk under 400")).toBeVisible();
  await expect
    .poll(leftSide)
    .toEqual(["Hide the pages of Lisbon in March", "tab:old", "tab:new", "Pages", "tab:loose"]);
  await expect.poll(() => shown("new")).toBe(false);
  const oldSearch = page.getByText("Old search", { exact: true }).first();
  await expect.element(oldSearch).toBeVisible();
  await deskRow("standing desk under 400").click();
  await expect.element(page.getByText("New search", { exact: true }).first()).toBeVisible();
  await expect.element(oldSearch).not.toBeInTheDocument();
  // Desks keep their places when another comes to the front (c32416925).
  await expect
    .poll(leftSide)
    .toEqual([
      "tab:old",
      "Hide the pages of standing desk under 400",
      "tab:new",
      "Pages",
      "tab:loose",
    ]);
  for (const tab of [newTab, ordinaryTab]) await expect.element(tab).toBeVisible();
  await expect.poll(() => shown("old")).toBe(false);
  for (const id of ["old", "new", "loose"])
    expect(document.querySelectorAll(`[data-zephium-tab-id="${id}"]`)).toHaveLength(1);
  expect(tabs.tabs().map((tab) => tab.id)).toEqual(["home", "old", "new", "loose"]);
});

test("private Home has no desk shelf and sends no desk commands", async () => {
  useShelf();
  await open({ private: true, tabs: [TABS[0]!] });
  await expect.element(page.getByRole("button", { name: "Desk", exact: true })).toBeVisible();
  await expect.element(page.getByRole("button", { name: "New desk" })).not.toBeInTheDocument();
  await expect.element(page.getByRole("button", { name: "All desks" })).not.toBeInTheDocument();
  expect(native.deskCall).not.toHaveBeenCalled();
});

for (const theme of ["light", "dark"])
  for (const width of [1100, 1440])
    test(`desk list and rail popover, ${theme}, ${width}`, async () => {
      useShelf();
      document.documentElement.dataset.theme = theme;
      document.documentElement.dataset.material = "none";
      await page.viewport(width, 850);
      await open();
      await expect.element(deskRow("Lisbon in March")).toBeVisible();
      await snap("desk-list", theme, width);

      sidebar.adoptMode("compact");
      const toggle = page.getByRole("button", { name: "All desks", exact: true });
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

test("native menu intents show every desk and create a desk once", async () => {
  useShelf();
  await open();
  await expect.element(deskRow("Lisbon in March")).toBeVisible();
  // The menu's desk switch opens the Desks overview since 54a448836.
  emitNativeEvent("uiCommand", "desk.switch");
  const overview = page.getByRole("dialog", { name: "Desks" });
  await expect.element(overview).toBeVisible();
  await expect.element(overview.getByRole("combobox", { name: "Find a desk" })).toHaveFocus();
  await expect.poll(() => overview.getByRole("option").elements().length).toBe(5);
  await userEvent.keyboard("{Escape}");
  await expect.element(overview).not.toBeInTheDocument();

  sidebar.adoptMode("compact");
  emitNativeEvent("uiCommand", "desk.new");
  await expect
    .poll(() => native.deskCall.mock.calls.filter(([intent]) => intent.kind === "create"))
    .toEqual([[{ kind: "create", title: "" }]]);
  await expect.element(page.getByRole("group", { name: SHELF })).not.toBeInTheDocument();
  sidebar.adoptMode("default");
  await expect.element(deskRow(UNNAMED)).toBeVisible();
  expect(native.deskCall.mock.calls.filter(([intent]) => intent.kind === "create")).toHaveLength(1);
});

const inboxCounts = (needs_you: number, results: number) => ({
  kind: "counts" as const,
  counts: { needs_you, results, updates: 0, captures: 0 },
});

// The desk's day line went in ef5769980: what waits is a count on Tasks, and Tasks opens its tool.
test("what waits in the Inbox is a count on Tasks, not a line on the desk, and Tasks opens it", async () => {
  await page.viewport(1440, 900);
  native.inboxCall.mockResolvedValue(inboxCounts(2, 1));
  await open();
  const tasks = page.getByRole("button", { name: "Tasks, 2 things need you", exact: true });
  await expect.element(tasks).toBeVisible();
  expect(document.querySelector(".tool[data-morph='tool:tasks'] .count")?.textContent).toBe("2");
  expect(document.querySelector(".desk .day-words, .desk [aria-label='Your day']")).toBeNull();
  await tasks.click();
  await expect.poll(() => toolHost.activeTool()).toBe("tasks");
  expect(native.runCommand).not.toHaveBeenCalledWith("browser.tasks");
  toolHost.close();
});

test("an empty desk is the new tab: the sky, the name and the time, with no greeting or hint", async () => {
  await page.viewport(1440, 900);
  let screen = await open();
  await expect.poll(() => document.querySelector(".desk .rest time")).not.toBeNull();
  expect(document.querySelector(".desk .rest canvas.sky-print")).not.toBeNull();
  expect(document.querySelector(".desk .rest svg.mark")?.getAttribute("aria-label")).toBe(
    "Zephium",
  );
  expect(document.querySelector(".desk .day-words")).toBeNull();
  expect(document.querySelector(".desk .rest")?.textContent).not.toMatch(/Search, |Good /u);
  close(screen);
  native.inboxCall.mockClear().mockResolvedValue(inboxCounts(3, 4));
  screen = await open({ private: true, tabs: [TABS[0]!] });
  await expect.element(searchField()).toBeVisible();
  expect(document.querySelector(".desk .rest .tasks")).toBeNull();
  expect(native.inboxCall).not.toHaveBeenCalled();
  close(screen);
});

/** The agent on the desk is the desk's own: it is offered once a desk is in front. */
async function openOnDesk(options: WindowState = {}) {
  await page.viewport(1440, 900);
  const scene = useShelf();
  const listed = await scene.call({ kind: "list", limit: 1, after: null });
  assert(listed.kind === "listed" && listed.desks[0]);
  native.desk = deskHome(listed.desks[0]);
  return open({ ...options, selected: listed.desks[0].id });
}

const searchField = () =>
  page.getByRole("combobox", { name: "Search the web or enter an address" });
const agentSide = () => page.getByRole("radio", { name: "Agent", exact: true });
// The platform is mocked as macOS above.
const flip = "{Meta>}/{/Meta}";
const markCount = () => document.querySelectorAll(".desk .field .zephium-tile").length;

test("⌘/ turns the dock's switch; Search leads with its glass and Agent with the +", async () => {
  await openOnDesk();
  const field = searchField();
  await expect.element(agentSide()).toHaveAttribute("aria-checked", "false");
  expect(markCount()).toBe(0);
  await expect.poll(() => document.querySelector(".desk .field .lead .glass")).not.toBeNull();
  expect(document.querySelector(".desk .field .lead[data-plus]")).toBeNull();
  await field.click();
  await userEvent.keyboard(flip);
  const ask = page.getByRole("combobox", { name: "Ask Zephium" });
  await expect.element(ask).toHaveFocus();
  await expect.element(ask).toHaveAttribute("placeholder", "Ask Zephium…");
  await expect.element(agentSide()).toHaveAttribute("aria-checked", "true");
  // Agent never leads with Search's glass; its + comes with the desk's composer.
  await expect.poll(() => document.querySelector(".desk .field .lead .glass")).toBeNull();
  // Our agent is its character, never the old two-half mark.
  expect(markCount()).toBe(0);

  await userEvent.keyboard(flip);
  await expect.element(field).toHaveFocus();
  await expect.element(agentSide()).toHaveAttribute("aria-checked", "false");
  await expect.poll(() => document.querySelector(".desk .field .lead .glass")).not.toBeNull();
  await userEvent.keyboard("{Escape}");
  await expect.element(field).toHaveFocus();
  await userEvent.keyboard("{Escape}");
  await expect.element(field).not.toHaveFocus();
  await expect.element(agentSide()).toHaveAttribute("aria-checked", "false");
});

test("a private window keeps the agent's side quiet, says why, and reads no agent", async () => {
  await open({ private: true, tabs: [TABS[0]!] });
  await expect.element(searchField()).toBeVisible();
  await expect.element(agentSide()).toBeDisabled();
  expect(document.querySelector("[data-field-dock]")?.getAttribute("title")).toBe(
    "An agent can't work on a desk yet.",
  );
  // Asking for the agent anyway says why, once, in place.
  await searchField().fill("plan a weekend");
  await userEvent.keyboard("{Meta>}{Enter}{/Meta}");
  await expect
    .element(page.getByRole("status").filter({ hasText: "An agent can't work on a desk yet." }))
    .toBeVisible();
  await expect.poll(markCount).toBe(0);
  expect(native.agentCall).not.toHaveBeenCalled();
});

test("switching AI off turns the switch back to search and leaves the agent's side quiet", async () => {
  await preferences.init();
  await openOnDesk();
  await expect.element(agentSide()).toHaveAttribute("aria-checked", "false");
  await searchField().click();
  await userEvent.keyboard(flip);
  await expect.element(agentSide()).toHaveAttribute("aria-checked", "true");
  emitNativeEvent("uiCommand", "preference.ai.enabled=false");
  await expect.poll(preferences.aiEnabled).toBe(false);
  await expect.element(agentSide()).toHaveAttribute("aria-checked", "false");
  await expect.element(agentSide()).toBeDisabled();
  await expect.element(searchField()).toHaveFocus();
  await expect.poll(markCount).toBe(0);
});
