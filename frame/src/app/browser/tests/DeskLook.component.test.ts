import "$styles/global.css";
import { afterEach, assert, beforeAll, beforeEach, expect, test, vi } from "vitest";
import { render } from "vitest-browser-svelte";
import { page, userEvent } from "vitest/browser";
import type {
  DeskIntentV1,
  DeskResponseV1,
  HomeDeskV1,
  ItemsState,
  SidebarNodeView,
  TabView,
} from "$shared/ipc/bindings";
import { emitNativeEvent } from "$shared/testing/native-events";
import { revision, spaceFixture, tabFixture } from "$shared/testing/fixtures";
import { favicons } from "$domain/favicons";
import { surface } from "$domain/surface";
import { tabs } from "$domain/tabs";
import { uiCommands } from "$domain/ui-commands";
import { init as showing } from "$session/home-show.svelte";
import * as sidebar from "$session/sidebar-mode.svelte";
import * as motion from "$session/motion.svelte";
import * as fixture from "$shared/testing/home-scenes";
import { deskScene } from "$shared/testing/desk-scenes";
import { wireSearch } from "$shared/testing/home-wire";
import { picturedWire } from "$shared/testing/home-pictures";
import Shell from "../Shell.svelte";

const native = vi.hoisted(() => ({
  searches: [] as unknown[],
  desk: null as HomeDeskV1 | null,
  deskCall: vi.fn<(intent: DeskIntentV1) => Promise<DeskResponseV1>>(),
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
    chromeModal: native.chromeModal,
    homeSnapshot: async () => ({ ...snapshot(native.searches as never), desk: native.desk }),
    homeOpenTarget: accepted,
    homeOpenResults: accepted,
    homeFocusSearch: accepted,
    homeForgetSearch: accepted,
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
  native.deskCall.mockResolvedValue({ kind: "error", error: "unavailable" });
  native.chromeModal.mockClear();
  icons = [];
});
afterEach(() => {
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
async function open(options: { active?: string; tabs?: TabView[]; private?: boolean } = {}) {
  await surface.init();
  await uiCommands.init();
  await tabs.init();
  await favicons.init();
  emitNativeEvent("favicons", { surface: "chrome", profile_id: "profile-a", entries: icons });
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
  emitNativeEvent("itemsChanged", items);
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

function useShelf() {
  const scene = deskScene(undefined, undefined, { space: "space-a" });
  native.deskCall.mockImplementation(scene.call);
  return scene;
}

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
      emitNativeEvent("homeChanged", { profile: "profile-a", space: "space-a" });
    }
    return reply;
  });
  await open({
    tabs: [
      TABS[0]!,
      tabFixture({ id: "old", title: "Old tab", desk_id: oldDesk }),
      tabFixture({ id: "new", title: "New tab", desk_id: newDesk }),
      tabFixture({ id: "loose", title: "Ordinary tab" }),
    ],
  });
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
