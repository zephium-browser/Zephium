import "$styles/global.css";
import { afterEach, beforeAll, beforeEach, expect, test, vi } from "vitest";
import { render } from "vitest-browser-svelte";
import { page } from "vitest/browser";
import type { ItemsState, SidebarNodeView, TabView } from "$shared/ipc/bindings";
import { emitNativeEvent } from "$shared/testing/native-events";
import { revision, spaceFixture, tabFixture } from "$shared/testing/fixtures";
import { favicons } from "$domain/favicons";
import { surface } from "$domain/surface";
import { tabs } from "$domain/tabs";
import { init as showing } from "$session/home-show.svelte";
import * as sidebar from "$session/sidebar-mode.svelte";
import * as motion from "$session/motion.svelte";
import * as fixture from "$shared/testing/home-scenes";
import { picturedWire } from "$shared/testing/home-pictures";
import Shell from "../Shell.svelte";

const native = vi.hoisted(() => ({ searches: [] as unknown[] }));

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
    homeSnapshot: async () => snapshot(native.searches as never) as never,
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
  icons = [];
});
afterEach(() => {
  sidebar.setMode("default");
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
async function open(options: { active?: string; tabs?: TabView[] } = {}) {
  await surface.init();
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
    profile: { id: "profile-a", name: "Personal", kind: "default" },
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
