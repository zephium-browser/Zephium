import { afterEach, expect, test, vi } from "vitest";
import { render } from "vitest-browser-svelte";
import { page } from "vitest/browser";
import type {
  HomeDeskV1,
  TabView,
  WorkEnvironmentSnapshot,
  WorkPaneRect,
} from "$shared/ipc/bindings";
import { tabFixture } from "$shared/testing/fixtures";
import { favicons } from "$domain/favicons";
import { emitNativeEvent } from "$shared/testing/native-events";
import { mapSearchWire, TIDES, dest } from "$shared/testing/map-wire";
import { picturedWire } from "$shared/testing/home-pictures";
import type { Wire } from "$shared/testing/home-wire";
import Shell from "../Shell.svelte";
import { disposeDeskShell, initDeskShell, projectDesk } from "./desk-workspace-fixtures";
import { mockDeskEnvironment } from "./desk-workspace-mocks";

const profile = "profile-a";
const space = "space-a";
const native = vi.hoisted(() => ({
  home: null as HomeDeskV1 | null,
  searches: [] as Wire[],
  call: null as null | ((...args: never[]) => unknown),
  pane: { show: 0, rects: [] as WorkPaneRect[] },
  /** While set, native is still laying the page: show settles only once it resolves. */
  slow: null as Promise<void> | null,
}));

vi.mock("$shared/platform", () => ({ IS_MAC: true, IS_WINDOWS: false }));
vi.mock("$domain/home/model", async (original) => ({
  ...(await original<Record<string, unknown>>()),
  fitPicture: (value: unknown) =>
    typeof value === "string" && value.startsWith("data:image/jpeg;base64,") ? value : null,
}));
vi.mock("$shared/ipc/bindings", async () => {
  const { mockDeskBindings } = await import("./desk-workspace-mocks");
  const { snapshot } = await import("$shared/testing/home-wire");
  return mockDeskBindings({
    chromeModal: async () => {},
    homeSnapshot: async () => ({ ...snapshot(native.searches), desk: native.home }),
    workCall: (async (...args: never[]) => native.call!(...args)) as never,
    workPaneShow: async (_desk, target, rect) => {
      native.pane.show++;
      await native.slow;
      engine.lay(target.kind === "tab" ? target.id : "", rect, 1);
      return { accepted: true, operation_id: null };
    },
    workPaneSetRect: async (rect, generation) => engine.move(rect, generation),
    workPaneHide: async () => {
      engine.lift();
      return { accepted: true, operation_id: null };
    },
  });
});

afterEach(() => {
  engine.lift();
  native.pane = { show: 0, rects: [] };
  native.slow = null;
  disposeDeskShell();
  favicons.dispose();
  native.home = null;
  native.searches = [];
  document.documentElement.dataset.theme = "dark";
});

const desk: WorkEnvironmentSnapshot = {
  version: 1,
  id: "desk",
  profile,
  space,
  title: "Research",
  lifecycle: "active",
  revision: "1",
  areas: [],
  elements: [],
  view: { revision: "1", x: 0, y: 0, zoom_milli: 1000, placements: [] },
};

/**
 * Native's part, played in the page: the engine's own page laid over the hole
 * the moment asked for, and the layout fact native sends back.
 */
const engine = {
  page: null as HTMLElement | null,
  tab: "",
  lay(tab: string, rect: WorkPaneRect, generation: number) {
    this.tab = tab;
    if (!this.page) {
      this.page = document.body.appendChild(document.createElement("div"));
      this.page.className = "engine-stand-in";
      this.page.innerHTML = `<div class="card"><b>Your privacy choices</b><i></i><i></i><i class="short"></i><span><em>Reject</em><em>Accept</em></span></div>`;
    }
    this.move(rect, generation);
  },
  move(rect: WorkPaneRect, generation: number) {
    if (!this.page) return;
    native.pane.rects.push(rect);
    Object.assign(this.page.style, {
      left: `${rect.x}px`,
      top: `${rect.y}px`,
      width: `${rect.width}px`,
      height: `${rect.height}px`,
    });
    emitNativeEvent("layoutChanged", {
      dividers: [],
      work_pane: {
        tab: this.tab,
        ...(rect as Required<WorkPaneRect>),
        presented: true,
        generation,
      },
    });
  },
  lift() {
    if (!this.page) return;
    this.page.remove();
    this.page = null;
    emitNativeEvent("layoutChanged", { dividers: [], work_pane: null });
  },
};

const STAND_IN = `
.engine-stand-in { position: fixed; z-index: 10; display: grid; place-items: center; overflow: hidden;
  border-radius: 6px; background: #f6f6f4; font: 13px system-ui; color: #1b1b1b; }
.engine-stand-in .card { display: grid; gap: 10px; inline-size: 62%; padding: 22px; border-radius: 10px;
  background: #fff; box-shadow: 0 6px 24px rgb(0 0 0 / 12%); }
.engine-stand-in i { block-size: 8px; border-radius: 4px; background: #e4e4e0; }
.engine-stand-in i.short { inline-size: 60%; }
.engine-stand-in span { display: flex; justify-content: flex-end; gap: 8px; margin-block-start: 6px; }
.engine-stand-in em { padding: 6px 14px; border-radius: 6px; background: #ececea; font-style: normal; }
.engine-stand-in em:last-child { background: #1b6fd8; color: #fff; }`;

type Box = { left: number; top: number; right: number; bottom: number };
const boxOf = (element: Element): Box => element.getBoundingClientRect();
const meets = (a: Box, b: Box) =>
  a.left < b.right && a.right > b.left && a.top < b.bottom && a.bottom > b.top;
const all = (selector: string) => [...document.querySelectorAll(selector)];
const field = () => document.querySelector<HTMLElement>("[data-desk-field]")!;
const deskField = () => document.querySelector<HTMLElement>('[data-desk-field] [role="combobox"]')!;
const current = () => document.querySelector('.work-canvas .open[aria-current="true"]');

/**
 * The run in front reads from its top under the field at 80% or more, whole
 * where it fits; the earlier runs stand as stacks at its left, never cut at
 * the edge.
 */
function expectFramed() {
  const under = boxOf(field()).bottom;
  const island = boxOf(document.querySelector("[data-desk-foot]")!).top;
  const pieces = all(
    ".work-canvas .map-piece, .work-canvas .map .root, .work-canvas .map .well",
  ).map(boxOf);
  expect(pieces.length).toBeGreaterThan(0);
  expect(current()).toBeNull();
  const canvas = boxOf(document.querySelector(".work-canvas")!);
  const left = Math.min(...pieces.map((piece) => piece.left));
  const right = Math.max(...pieces.map((piece) => piece.right));
  const top = Math.min(...pieces.map((piece) => piece.top));
  const bottom = Math.max(...pieces.map((piece) => piece.bottom));
  expect(top).toBeGreaterThanOrEqual(under);
  expect(left).toBeGreaterThanOrEqual(canvas.left);
  if (right - left <= canvas.right - canvas.left - 96)
    expect(right).toBeLessThanOrEqual(canvas.right);
  if (bottom - top <= island - under - 96) expect(bottom).toBeLessThanOrEqual(island);
  for (const fold of all(".work-canvas .open").map(boxOf)) {
    expect(fold.right).toBeLessThan(left);
    expect(fold.right <= canvas.left || fold.left >= canvas.left, "a stack cut at the edge").toBe(
      true,
    );
  }
  const zoom = /scale\(([\d.]+)\)/u.exec(
    document.querySelector<HTMLElement>(".work-canvas .svelte-flow__viewport")?.style.transform ??
      "",
  );
  expect(Number(zoom?.[1] ?? 1)).toBeGreaterThanOrEqual(0.8);
}

/** No edge pill stands over a card or a piece of a map. */
function expectPillsClear() {
  const drawn = all(
    ".work-canvas .search-node:not(.lines), .work-canvas .map-piece, .work-canvas .map .root, .work-canvas .map .label, .work-canvas .map .well",
  ).map(boxOf);
  for (const pill of all(".pills .pill").map(boxOf))
    for (const thing of drawn) expect(meets(pill, thing)).toBe(false);
}

const minute = 60_000;
const BASE = Date.now() - 45 * minute;
const QUERIES = [
  "rust vs c++ performance",
  "linear changelog",
  "best espresso grinder",
  "notion pricing",
  "how tides work",
];

function searches(): Wire[] {
  return QUERIES.map((text, n) =>
    mapSearchWire({
      id: `q-${n}`,
      text,
      at: BASE + n * 10 * minute,
      list:
        n === QUERIES.length - 1
          ? TIDES
          : Array.from({ length: 5 }, (_, k) =>
              dest(`d${n}${k}`, k, { title: `${text} — result ${k + 1}` }),
            ),
    }),
  ).reverse();
}

let projected = 900;

function hold(wires: Wire[]) {
  const held = picturedWire(wires);
  native.searches = held.wires;
  emitNativeEvent("favicons", { surface: "chrome", profile_id: profile, entries: held.icons });
}

async function openDesk(wires: Wire[], tabs: TabView[] = []) {
  const held = picturedWire(wires);
  native.searches = held.wires;
  native.home = {
    id: desk.id,
    pages: [],
    pictures_dropped: false,
    held: 0,
    unreadable: 0,
    assets: [],
  };
  native.call = mockDeskEnvironment(desk) as never;
  await initDeskShell();
  await favicons.init();
  emitNativeEvent("favicons", { surface: "chrome", profile_id: profile, entries: held.icons });
  projectDesk(++projected, desk.id, profile, space, tabs);
  const screen = render(Shell);
  await expect
    .poll(() => document.querySelectorAll(".work-canvas .search-node").length, { timeout: 10_000 })
    .toBeGreaterThan(2);
  await expect
    .poll(() => document.querySelectorAll(".work-canvas .map-piece").length, { timeout: 10_000 })
    .toBeGreaterThan(tabs.length ? -1 : 4);
  await expect
    .poll(() => all(".work-canvas .map-piece").every((piece) => piece.textContent?.trim()), {
      timeout: 10_000,
    })
    .toBe(true);
  await new Promise((done) => setTimeout(done, 1600));
  return screen;
}

const shots = "../../../../../target/look/round-d-polish";
const SIZES = [
  [1280, 803],
  [1440, 900],
] as const;

async function look(theme: string, width: number, height: number) {
  document.documentElement.dataset.theme = theme;
  document.documentElement.dataset.material = "none";
  await page.viewport(width, height);
}

const settle = (ms = 1600) => new Promise((done) => setTimeout(done, ms));

for (const theme of ["light", "dark"])
  for (const [width, height] of SIZES) {
    test(`desk at rest, ${theme}, ${width}`, async () => {
      await look(theme, width, height);
      const screen = await openDesk(searches());
      expect(all(".work-canvas .open").length).toBeGreaterThanOrEqual(4);
      await page.screenshot({ path: `${shots}/rest-${theme}-${width}.png` });
      expectFramed();
      expectPillsClear();
      screen.unmount();
    }, 60_000);

    test(`a new search arrives, ${theme}, ${width}`, async () => {
      await look(theme, width, height);
      const screen = await openDesk(searches());
      const arriving = mapSearchWire({
        id: "q-new",
        text: "tide tables lisbon",
        at: Date.now(),
        list: Array.from({ length: 5 }, (_, k) =>
          dest(`n${k}`, k, { title: `Tide tables for Lisbon — source ${k + 1}` }),
        ),
      });
      hold([arriving, ...searches()]);
      emitNativeEvent("homeChanged", { profile, space });
      await expect
        .poll(() => document.querySelector(".work-canvas .map .root")?.textContent ?? "", {
          timeout: 10_000,
        })
        .toContain("tide tables lisbon");
      await settle();
      await page.screenshot({ path: `${shots}/arrival-${theme}-${width}.png` });
      expectFramed();
      expectPillsClear();
      screen.unmount();
    }, 60_000);

    test(`the overview from the menu with the field focused, ${theme}, ${width}`, async () => {
      await look(theme, width, height);
      const screen = await openDesk(searches());
      deskField().focus();
      expect(document.activeElement).toBe(deskField());
      emitNativeEvent("uiCommand", "desk.overview");
      await expect
        .poll(() => all(".work-canvas .open").length, { timeout: 10_000 })
        .toBe(QUERIES.length);
      await settle();
      await page.screenshot({ path: `${shots}/overview-${theme}-${width}.png` });
      expect(current()).not.toBeNull();
      const under = boxOf(field()).bottom;
      const island = boxOf(document.querySelector("[data-desk-foot]")!).top;
      for (const card of all(".work-canvas .open").map(boxOf)) {
        expect(card.top).toBeGreaterThanOrEqual(under);
        expect(card.bottom).toBeLessThanOrEqual(island);
        expect(card.left).toBeGreaterThanOrEqual(0);
        expect(card.right).toBeLessThanOrEqual(width);
      }
      expect(all(".pills .pill")).toHaveLength(0);
      screen.unmount();
    }, 60_000);

    test(`the engine asks first and its page shows in place, ${theme}, ${width}`, async () => {
      await look(theme, width, height);
      const style = document.head.appendChild(document.createElement("style"));
      style.textContent = STAND_IN;
      const asking = {
        ...mapSearchWire({
          id: "q-consent",
          text: "tide tables lisbon",
          list: [],
          failure: "consent",
        }),
        engine: "bing" as const,
        results_open: true,
      };
      const results = tabFixture({
        id: "results-tab",
        title: "Bing",
        url: "https://www.bing.com/search?q=tide+tables+lisbon",
        search: { id: "q-consent", text: "tide tables lisbon", results: true },
      } as Partial<TabView>);
      const screen = await openDesk([asking, ...searches()], [results]);
      const well = () => document.querySelector<HTMLElement>(".work-canvas .hole");
      await expect.poll(well, { timeout: 10_000 }).not.toBeNull();
      await settle(1500);
      await expect.poll(() => native.pane.show, { timeout: 5000 }).toBe(1);
      await settle(800);
      const hole = boxOf(well()!);
      const laid = native.pane.rects.at(-1)!;
      expect(Math.abs(laid.x! - hole.left)).toBeLessThanOrEqual(1);
      expect(Math.abs(laid.y! - hole.top)).toBeLessThanOrEqual(1);
      expect(Math.abs(laid.width! - (hole.right - hole.left))).toBeLessThanOrEqual(1);
      expect(hole.top).toBeGreaterThanOrEqual(boxOf(field()).bottom);
      expect(screen.container.textContent).toContain("Choose on Bing’s page");
      await page.screenshot({ path: `${shots}/consent-${theme}-${width}.png` });
      expectPillsClear();

      // A list over the desk takes the page down; it comes back when the list goes.
      const shown = native.pane.show;
      deskField().focus();
      deskField().setAttribute("aria-expanded", "true");
      await expect.poll(() => engine.page).toBeNull();
      deskField().setAttribute("aria-expanded", "false");
      await expect.poll(() => native.pane.show).toBe(shown + 1);
      screen.unmount();
      await expect.poll(() => engine.page).toBeNull();
      style.remove();
    }, 60_000);
  }

test("a page native is still laying follows the camera that moved meanwhile", async () => {
  await look("dark", 1280, 803);
  let release = () => {};
  native.slow = new Promise((done) => (release = done));
  const asking = {
    ...mapSearchWire({ id: "q-consent", text: "tide tables lisbon", list: [], failure: "consent" }),
    engine: "bing" as const,
    results_open: true,
  };
  const results = tabFixture({
    id: "results-tab",
    title: "Bing",
    url: "https://www.bing.com/search?q=tide+tables+lisbon",
    search: { id: "q-consent", text: "tide tables lisbon", results: true },
  } as Partial<TabView>);
  const screen = await openDesk([asking, ...searches()], [results]);
  const well = () => document.querySelector<HTMLElement>(".work-canvas .hole");
  await expect.poll(() => native.pane.show, { timeout: 10_000 }).toBe(1);
  // The person zooms out with a pinch: the island holds no zoom buttons.
  const pane = document.querySelector<HTMLElement>(".work-canvas .svelte-flow__zoom")!;
  const box = pane.getBoundingClientRect();
  for (let step = 0; step < 6; step++)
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
  await settle(800);
  release();
  // Laid where the hole stands now, or taken down when the hole no longer has room.
  await expect
    .poll(
      () => {
        if (!engine.page) return true;
        const hole = boxOf(well()!);
        const laid = native.pane.rects.at(-1)!;
        return (
          Math.abs(laid.x! - hole.left) <= 1 &&
          Math.abs(laid.width! - (hole.right - hole.left)) <= 1
        );
      },
      { timeout: 5000 },
    )
    .toBe(true);
  screen.unmount();
  await expect.poll(() => engine.page).toBeNull();
}, 60_000);

test("a long desk's overview fits every thread in rows, clear of the chrome", async () => {
  await look("dark", 1280, 803);
  const many = Array.from({ length: 16 }, (_, n) =>
    mapSearchWire({
      id: `m-${n}`,
      text: `thread ${n + 1}`,
      at: BASE + n * 3 * minute,
      list: Array.from({ length: 5 }, (_, k) => dest(`m${n}${k}`, k, { title: `result ${k + 1}` })),
    }),
  ).reverse();
  const asking = {
    ...mapSearchWire({ id: "q-consent", text: "tide tables lisbon", list: [], failure: "consent" }),
    engine: "bing" as const,
    results_open: true,
  };
  const results = tabFixture({
    id: "results-tab",
    title: "Bing",
    url: "https://www.bing.com/search?q=tide+tables+lisbon",
    search: { id: "q-consent", text: "tide tables lisbon", results: true },
  } as Partial<TabView>);
  const screen = await openDesk([asking, ...many], [results]);
  await expect.poll(() => native.pane.show, { timeout: 10_000 }).toBe(1);
  emitNativeEvent("uiCommand", "desk.overview");
  await expect.poll(() => all(".work-canvas .open").length, { timeout: 10_000 }).toBe(17);
  await settle(2400);
  await page.screenshot({ path: `${shots}/overview-long-dark-1280.png` });
  const cards = all(".work-canvas .open").map(boxOf);
  expect(new Set(cards.map((card) => Math.round(card.top))).size).toBeGreaterThan(1);
  const under = boxOf(field()).bottom;
  const island = boxOf(document.querySelector("[data-desk-foot]")!).top;
  const side = document.querySelector(".browser-sidebar");
  const start = side ? boxOf(side).right : 0;
  for (const card of cards) {
    expect(card.top).toBeGreaterThanOrEqual(under);
    expect(card.bottom).toBeLessThanOrEqual(island);
    expect(card.left).toBeGreaterThanOrEqual(start);
    expect(card.right).toBeLessThanOrEqual(1280);
  }
  expect(all(".pills .pill")).toHaveLength(0);
  screen.unmount();
}, 60_000);
