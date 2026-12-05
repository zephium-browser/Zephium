import "$styles/global.css";
import { afterEach, expect, test, vi } from "vitest";
import { render } from "vitest-browser-svelte";
import { page } from "vitest/browser";
import type {
  commands,
  HomeDeskV1,
  MomentView,
  ThreadView,
  WorkEnvironmentSnapshot,
} from "$shared/ipc/bindings";
import { favicons } from "$domain/favicons";
import { tabs } from "$domain/tabs";
import { emitNativeEvent } from "$shared/testing/native-events";
import { revision, spaceFixture, tabFixture } from "$shared/testing/fixtures";
import { mapSearchWire, TIDES, dest, destinations } from "$shared/testing/map-wire";
import type { TabView } from "$shared/ipc/bindings";
import { picturedWire } from "$shared/testing/home-pictures";
import { ended, wireSearch, type Wire } from "$shared/testing/home-wire";
import Shell from "../Shell.svelte";
import { disposeDeskShell, initDeskShell, projectDesk } from "./desk-workspace-fixtures";
import { mockDeskEnvironment } from "./desk-workspace-mocks";

const profile = "profile-a";
const space = "space-a";
const native = vi.hoisted(() => ({
  home: null as HomeDeskV1 | null,
  searches: [] as Wire[],
  threads: null as ThreadView[] | null,
  call: null as null | ((...args: never[]) => unknown),
}));

vi.mock("$shared/platform", () => ({ IS_MAC: true, IS_WINDOWS: false }));
vi.mock("$shared/ipc/bindings", async () => {
  const { mockDeskBindings } = await import("./desk-workspace-mocks");
  const { snapshot } = await import("$shared/testing/home-wire");
  return mockDeskBindings({
    chromeModal: async () => {},
    homeSnapshot: async () => ({ ...snapshot(native.searches), desk: native.home }),
    deskCall: (async (intent: { kind: string; desk?: string }) =>
      intent.kind === "desk_threads" && native.threads
        ? {
            kind: "threads",
            view: {
              profile: "profile-a",
              desk: intent.desk,
              threads: native.threads,
              next: null,
              pin_limit: 8,
            },
          }
        : { kind: "listed", desks: [], next: null, selected: null, held: 0 }) as never,
    workCall: (async (...args: never[]) => native.call!(...args)) as never,
    workPaneShow: async () => ({ accepted: true, operation_id: null }),
    workPaneSetRect: async () => {},
    workPaneHide: async () => ({ accepted: true, operation_id: null }),
  });
});

afterEach(() => {
  disposeDeskShell();
  favicons.dispose();
  native.home = null;
  native.searches = [];
  native.threads = null;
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

const minute = 60_000;
const BASE = Date.now() - 45 * minute;
const QUERIES = ["rust vs c++ performance", "linear changelog", "best espresso grinder"];

function searches(reading?: number): Wire[] {
  return [...QUERIES, "how tides work"]
    .map((text, n) =>
      mapSearchWire({
        id: `q-${n}`,
        text,
        at: BASE + n * 10 * minute,
        reading: n === reading,
        list:
          n === QUERIES.length
            ? TIDES
            : Array.from({ length: 5 }, (_, k) =>
                dest(`d${n}${k}`, k, { title: `${text} — result ${k + 1}` }),
              ),
      }),
    )
    .reverse();
}

let projected = 1200;
const checkpoints: { x: number; y: number; zoom_milli: number }[] = [];
/** The desk as native stores it: a camera write against a stale revision is refused. */
const stored = { snapshot: desk, slow: 0 };
const next = (revision: string) => String(BigInt(revision) + 1n);
const changed = () =>
  setTimeout(() => emitNativeEvent("workEnvironmentChanged", { profile, environment: desk.id }));

function nativeDesk(): typeof commands.workCall {
  const rest = mockDeskEnvironment(desk);
  stored.snapshot = desk;
  stored.slow = 0;
  checkpoints.length = 0;
  return async (owner, call) => {
    if (call.kind !== "environment") return rest(owner, call);
    const { request } = call;
    const reply = (inner: unknown) =>
      ({ version: 1, profile: owner, reply: { kind: "environment", reply: inner } }) as never;
    if (request.kind === "read_selected") {
      const snapshot = stored.snapshot;
      await settle(stored.slow);
      return reply({ kind: "snapshot", snapshot });
    }
    if (request.kind !== "checkpoint") return rest(owner, call);
    checkpoints.push(request.view);
    const current = stored.snapshot;
    if (current.view.revision !== request.expected)
      return { version: 1, profile: owner, reply: { kind: "error", error: "conflict" } };
    const applied = next(request.expected);
    stored.snapshot = { ...current, view: { ...request.view, revision: applied } };
    changed();
    return reply({
      kind: "checkpointed",
      expected: request.expected,
      applied_view_revision: applied,
      replayed: false,
      snapshot: stored.snapshot,
    });
  };
}

/** Native places something on the desk: the arrangement moves on, the camera it holds does not. */
function nativePlaces() {
  const current = stored.snapshot;
  stored.snapshot = {
    ...current,
    view: { ...current.view, revision: next(current.view.revision) },
  };
  changed();
}

function hold(wires: Wire[]) {
  const held = picturedWire(wires);
  native.searches = held.wires;
  emitNativeEvent("favicons", { surface: "chrome", profile_id: profile, entries: held.icons });
}

async function openDesk(wires: Wire[], pieces = 4) {
  native.home = {
    id: desk.id,
    pages: [],
    pictures_dropped: false,
    held: 0,
    unreadable: 0,
    assets: [],
  };
  native.call = nativeDesk() as never;
  await initDeskShell();
  await favicons.init();
  hold(wires);
  projectDesk(++projected, desk.id, profile, space);
  const screen = render(Shell);
  await expect
    .poll(() => document.querySelectorAll(".work-canvas .search-node").length, { timeout: 10_000 })
    .toBeGreaterThanOrEqual(2);
  await expect
    .poll(() => document.querySelectorAll(".work-canvas .map-piece").length, { timeout: 10_000 })
    .toBeGreaterThan(pieces);
  await settle(1800);
  return screen;
}

const settle = (ms: number) => new Promise((done) => setTimeout(done, ms));
const frame = () => new Promise((done) => requestAnimationFrame(() => done(null)));

/** Where the desk is seen from, as the flow draws it. */
function view() {
  const transform =
    document.querySelector<HTMLElement>(".work-canvas .svelte-flow__viewport")?.style.transform ??
    "";
  const [x, y, zoom] = (transform.match(/-?[\d.]+(?:e-?\d+)?/gu) ?? []).map(Number);
  return { x: x!, y: y!, zoom: zoom! };
}

const canvas = () => document.querySelector<HTMLElement>(".work-canvas")!;
const pane = () => document.querySelector<HTMLElement>(".work-canvas .svelte-flow__pane")!;

/** A trackpad pinch WebKit reads as a held Control wheel, a frame at a time. */
async function pinch(at: { x: number; y: number }, steps: number, deltaY: number) {
  for (let step = 0; step < steps; step++) {
    canvas().dispatchEvent(
      new WheelEvent("wheel", {
        clientX: at.x,
        clientY: at.y,
        deltaY,
        ctrlKey: true,
        bubbles: true,
        cancelable: true,
      }),
    );
    await frame();
  }
}

/** Two fingers moving on the trackpad: the flow pans. */
async function scroll(dx: number, dy: number, steps = 6) {
  for (let step = 0; step < steps; step++) {
    pane().dispatchEvent(
      new WheelEvent("wheel", {
        deltaX: dx / steps,
        deltaY: dy / steps,
        bubbles: true,
        cancelable: true,
      }),
    );
    await frame();
  }
}

function expectStill(at: { x: number; y: number; zoom: number }) {
  const now = view();
  expect(Math.abs(now.x - at.x)).toBeLessThan(0.5);
  expect(Math.abs(now.y - at.y)).toBeLessThan(0.5);
  expect(Math.abs(now.zoom - at.zoom)).toBeLessThan(0.001);
}

/** Watches the camera for a while: every frame must stand where the person left it. */
async function watch(at: { x: number; y: number; zoom: number }, ms: number) {
  const end = performance.now() + ms;
  while (performance.now() < end) {
    expectStill(at);
    await frame();
  }
  expectStill(at);
}

test("a zoom at the pointer stays where the person left it through everything native refreshes", async () => {
  await page.viewport(1280, 803);
  const screen = await openDesk(searches());
  const box = canvas().getBoundingClientRect();
  const point = { x: box.left + box.width * 0.3, y: box.top + box.height * 0.6 };
  const before = view();
  await pinch(point, 10, -6);
  const zoomed = view();
  expect(zoomed.zoom).toBeGreaterThan(before.zoom);
  // The world point under the pointer stays under it.
  const anchor = (v: typeof before) => ({
    x: (point.x - box.left - v.x) / v.zoom,
    y: (point.y - box.top - v.y) / v.zoom,
  });
  expect(anchor(zoomed).x).toBeCloseTo(anchor(before).x, 0);
  expect(anchor(zoomed).y).toBeCloseTo(anchor(before).y, 0);
  await scroll(120, -80);
  await settle(900);
  const left = view();
  expect(checkpoints.length).toBeGreaterThan(0);

  // Native reads the desk again: the same searches, then new pictures and icons.
  emitNativeEvent("homeChanged", { profile, space });
  await watch(left, 1200);
  hold(searches());
  emitNativeEvent("homeChanged", { profile, space });
  await watch(left, 1200);
  emitNativeEvent("workEnvironmentChanged", { profile, environment: desk.id });
  window.dispatchEvent(new Event("focus"));
  await watch(left, 1200);
  screen.unmount();
}, 60_000);

test("after a zoom settles, the next pan keeps the zoom the person chose", async () => {
  await page.viewport(1280, 803);
  const screen = await openDesk(searches());
  const box = canvas().getBoundingClientRect();
  await pinch({ x: box.left + box.width * 0.4, y: box.top + box.height * 0.5 }, 10, 8);
  const zoomed = view();
  await settle(700);
  expectStill(zoomed);
  await scroll(-90, 60);
  await settle(400);
  const panned = view();
  expect(Math.abs(panned.zoom - zoomed.zoom)).toBeLessThan(0.001);
  expect(panned.x - zoomed.x).toBeCloseTo(90, 0);
  expect(panned.y - zoomed.y).toBeCloseTo(-60, 0);
  await settle(900);
  await watch(panned, 600);

  // A key zoom, then a drag: the drag starts from the zoom the keys left.
  window.dispatchEvent(
    new KeyboardEvent("keydown", { key: "=", metaKey: true, bubbles: true, cancelable: true }),
  );
  await settle(700);
  const stepped = view();
  expect(stepped.zoom).toBeGreaterThan(panned.zoom);
  await scroll(40, 40);
  await settle(400);
  expect(Math.abs(view().zoom - stepped.zoom)).toBeLessThan(0.001);
  screen.unmount();
}, 60_000);

test("an older search's map arriving does not move a camera the person moved", async () => {
  await page.viewport(1280, 803);
  const screen = await openDesk(searches(1));
  const box = canvas().getBoundingClientRect();
  await pinch({ x: box.left + box.width * 0.6, y: box.top + box.height * 0.4 }, 8, 5);
  await scroll(-60, 140);
  await settle(900);
  const left = view();
  hold(searches());
  emitNativeEvent("homeChanged", { profile, space });
  await watch(left, 2000);
  screen.unmount();
}, 60_000);

test("a new search arrives in view, its map growing where the camera went, after the person panned away", async () => {
  await page.viewport(1280, 803);
  const screen = await openDesk(searches());
  const box = canvas().getBoundingClientRect();
  const mouse = (type: string, x: number, y: number) =>
    new MouseEvent(type, {
      view: window,
      bubbles: true,
      cancelable: true,
      clientX: x,
      clientY: y,
      buttons: type === "mouseup" ? 0 : 1,
    });
  const from = { x: box.left + 60, y: box.bottom - 140 };
  pane().dispatchEvent(mouse("mousedown", from.x, from.y));
  for (let step = 1; step <= 8; step++) {
    window.dispatchEvent(mouse("mousemove", from.x + step * 60, from.y - step * 50));
    await frame();
  }
  window.dispatchEvent(mouse("mouseup", from.x + 480, from.y - 400));
  await scroll(600, 900);
  await settle(900);
  const asked = mapSearchWire({
    id: "q-new",
    text: "rust async runtimes",
    at: Date.now(),
    reading: true,
    live: true,
  });
  hold([asked, ...searches()]);
  emitNativeEvent("homeChanged", { profile, space });
  await expect
    .poll(() => document.querySelector('[data-canvas-stop="s:q-new"]'), { timeout: 10_000 })
    .not.toBeNull();
  await settle(400);
  const list = Array.from({ length: 6 }, (_, k) =>
    dest(`n${k}`, k, { title: `rust async runtimes — result ${k + 1}` }),
  );
  for (const change of [destinations(2, list), ended(3)]) {
    emitNativeEvent("homeMapChanged", { map: "map-q-new", search: "q-new", change });
    await settle(300);
  }
  await settle(2200);
  const room = canvas().getBoundingClientRect();
  const inView = (element: Element | null) => {
    const box = element?.getBoundingClientRect();
    return (
      !!box &&
      box.width > 0 &&
      box.left >= room.left - 1 &&
      box.right <= room.right + 1 &&
      box.top >= room.top - 1 &&
      box.bottom <= room.bottom + 1
    );
  };
  expect(inView(document.querySelector('[data-canvas-stop="s:q-new"]')), "its head").toBe(true);
  const map = document.querySelector('.work-canvas [aria-label="Map for rust async runtimes"]');
  const pieces = [...(map?.querySelectorAll(".map-piece") ?? [])];
  expect(pieces.length).toBeGreaterThan(3);
  expect(pieces.filter((piece) => !inView(piece)).length, "map pieces out of view").toBe(0);
  screen.unmount();
}, 60_000);

test("a zoom during the opening hold is the person's, and the desk never snaps back", async () => {
  await page.viewport(1280, 803);
  native.home = {
    id: desk.id,
    pages: [],
    pictures_dropped: false,
    held: 0,
    unreadable: 0,
    assets: [],
  };
  native.call = nativeDesk() as never;
  await initDeskShell();
  await favicons.init();
  hold(searches());
  projectDesk(++projected, desk.id, profile, space);
  const screen = await render(Shell);
  await expect
    .poll(() => document.querySelectorAll(".work-canvas .map-piece").length, { timeout: 10_000 })
    .toBeGreaterThan(4);
  const box = canvas().getBoundingClientRect();
  await pinch({ x: box.left + 400, y: box.top + 300 }, 8, -6);
  await scroll(0, 120);
  await settle(400);
  const left = view();
  hold(searches());
  emitNativeEvent("homeChanged", { profile, space });
  await watch(left, 2400);
  screen.unmount();
}, 60_000);

/** The person goes to a page in another tab, then back to the desk's tab. */
function showTab(active: "page" | "desk") {
  const rev = revision(++projected);
  const deskTab = tabFixture({
    id: "desk-tab",
    url: null,
    home: true,
    desk_id: desk.id,
    projection_revision: rev,
  });
  const pageTab = tabFixture({ id: "page-tab", projection_revision: rev });
  emitNativeEvent("itemsChanged", {
    projection_revision: rev,
    profile: { id: profile, name: "Personal", kind: "default" },
    spaces: [spaceFixture(space, "Personal")],
    active_space_id: space,
    selected_desk_id: desk.id,
    nodes: [],
    tabs: [deskTab, pageTab],
    active: active === "desk" ? deskTab.id : pageTab.id,
    split_group: null,
    home: active === "desk",
  });
}

test("back on the desk from a page, the camera stands where the person left it", async () => {
  await page.viewport(1280, 803);
  const screen = await openDesk(searches());
  const box = canvas().getBoundingClientRect();
  await pinch({ x: box.left + box.width * 0.7, y: box.top + box.height * 0.5 }, 10, 6);
  await scroll(-200, 160);
  await settle(900);
  const left = view();
  expect(checkpoints.at(-1)).toEqual({
    ...checkpoints.at(-1),
    x: Math.round(left.x),
    y: Math.round(left.y),
    zoom_milli: Math.round(left.zoom * 1000),
  });
  showTab("page");
  await expect.poll(() => document.querySelector(".work-canvas")).toBeNull();
  showTab("desk");
  await expect
    .poll(() => document.querySelectorAll(".work-canvas .map-piece").length, { timeout: 10_000 })
    .toBeGreaterThan(4);
  await settle(1800);
  const back = view();
  expect(Math.abs(back.x - Math.round(left.x))).toBeLessThan(1);
  expect(Math.abs(back.y - Math.round(left.y))).toBeLessThan(1);
  expect(Math.abs(back.zoom - left.zoom)).toBeLessThan(0.001);
  screen.unmount();
}, 60_000);

test("native placing something keeps the desk where it stands", async () => {
  await page.viewport(1280, 803);
  const screen = await openDesk(searches());
  const opened = view();
  nativePlaces();
  await watch(opened, 1500);
  const box = canvas().getBoundingClientRect();
  await pinch({ x: box.left + box.width * 0.4, y: box.top + box.height * 0.5 }, 8, -6);
  await scroll(80, 60);
  await settle(900);
  const left = view();
  nativePlaces();
  await watch(left, 1500);
  await pinch({ x: box.left + box.width * 0.5, y: box.top + box.height * 0.3 }, 6, 6);
  await settle(900);
  const last = view();
  expect(stored.snapshot.view).toMatchObject({
    x: Math.round(last.x),
    y: Math.round(last.y),
    zoom_milli: Math.round(last.zoom * 1000),
  });
  screen.unmount();
}, 60_000);

test("a camera that settles while native is still telling of a placement is kept and saved", async () => {
  await page.viewport(1280, 803);
  const screen = await openDesk(searches());
  stored.slow = 600;
  const box = canvas().getBoundingClientRect();
  nativePlaces();
  await pinch({ x: box.left + box.width * 0.5, y: box.top + box.height * 0.5 }, 8, -6);
  await settle(2500);
  const left = view();
  expect(stored.snapshot.view).toMatchObject({
    x: Math.round(left.x),
    y: Math.round(left.y),
    zoom_milli: Math.round(left.zoom * 1000),
  });
  expect(document.querySelector(".work-canvas")?.closest("main")?.textContent).not.toContain(
    "Discard",
  );
  screen.unmount();
}, 60_000);

/** Everything native tells the desk while the person looks at it. */
async function refreshes(left: { x: number; y: number; zoom: number }) {
  hold(searches());
  emitNativeEvent("homeChanged", { profile, space });
  emitNativeEvent("workEnvironmentChanged", { profile, environment: desk.id });
  await watch(left, 1200);
}

test("a WebKit pinch, a drag and the zoom keys each leave the camera where the person put it", async () => {
  await page.viewport(1280, 803);
  const screen = await openDesk(searches());
  const box = canvas().getBoundingClientRect();
  const at = { clientX: box.left + box.width * 0.35, clientY: box.top + box.height * 0.55 };
  const gesture = (name: string, scale: number) =>
    canvas().dispatchEvent(Object.assign(new Event(name, { cancelable: true }), at, { scale }));
  const before = view();
  gesture("gesturestart", 1);
  for (const scale of [1.05, 1.1, 1.18, 1.25, 1.3]) {
    gesture("gesturechange", scale);
    await frame();
  }
  gesture("gestureend", 1.3);
  await frame();
  const pinched = view();
  expect(pinched.zoom).toBeCloseTo(before.zoom * 1.3, 3);
  expect((at.clientX - box.left - pinched.x) / pinched.zoom).toBeCloseTo(
    (at.clientX - box.left - before.x) / before.zoom,
    0,
  );
  await settle(600);
  await refreshes(view());

  const mouse = (type: string, x: number, y: number) =>
    new MouseEvent(type, {
      view: window,
      bubbles: true,
      cancelable: true,
      clientX: x,
      clientY: y,
      buttons: type === "mouseup" ? 0 : 1,
    });
  const from = { x: box.left + 40, y: box.bottom - 120 };
  pane().dispatchEvent(mouse("mousedown", from.x, from.y));
  for (let step = 1; step <= 6; step++) {
    window.dispatchEvent(mouse("mousemove", from.x + step * 20, from.y - step * 10));
    await frame();
  }
  window.dispatchEvent(mouse("mouseup", from.x + 120, from.y - 60));
  await settle(600);
  await refreshes(view());

  // The zoom buttons left the island; the zoom keys stand for them.
  window.dispatchEvent(
    new KeyboardEvent("keydown", { key: "-", metaKey: true, bubbles: true, cancelable: true }),
  );
  await settle(900);
  await refreshes(view());
  screen.unmount();
}, 60_000);

test("a glide to the next moment that the person interrupts stops at once", async () => {
  await page.viewport(1280, 803);
  const screen = await openDesk(searches());
  const opened = view();
  emitNativeEvent("uiCommand", "desk.previousMoment");
  await expect.poll(() => view().y !== opened.y || view().x !== opened.x).toBe(true);
  const box = canvas().getBoundingClientRect();
  await pinch({ x: box.left + box.width * 0.5, y: box.top + box.height * 0.5 }, 4, -4);
  const caught = view();
  await watch(caught, 1500);
  await refreshes(caught);
  screen.unmount();
}, 60_000);

test("the engine's page well opening under a camera the person moved leaves it there", async () => {
  await page.viewport(1280, 803);
  const asking = {
    ...mapSearchWire({ id: "q-consent", text: "tide tables lisbon", list: [], failure: "consent" }),
    engine: "bing" as const,
    results_open: true,
  };
  const screen = await openDesk([asking, ...searches()], -1);
  const box = canvas().getBoundingClientRect();
  await pinch({ x: box.left + box.width * 0.5, y: box.top + box.height * 0.6 }, 8, 6);
  await scroll(40, -120);
  await settle(900);
  const left = view();
  const results = tabFixture({
    id: "results-tab",
    title: "Bing",
    url: "https://www.bing.com/search?q=tide+tables+lisbon",
    search: { id: "q-consent", text: "tide tables lisbon", results: true },
  } as Partial<TabView>);
  projectDesk(++projected, desk.id, profile, space, [results]);
  await expect.poll(() => document.querySelector(".work-canvas .hole")).not.toBeNull();
  await watch(left, 2000);
  screen.unmount();
}, 60_000);

/** One native thread of searches, each after the first asked from the one before it. */
function thread(id: string, moments: readonly { id: string; text: string; at: number }[]) {
  const views = moments.map((one, index): MomentView => ({
    id: one.id,
    kind: "search",
    query: one.text,
    engine: null,
    agent: null,
    at: one.at,
    map_ref: null,
    result_ref: null,
    source_moment: index ? moments[index - 1]!.id : null,
    pages: [],
    contacted_hosts: 0,
  }));
  return {
    id: id as ThreadView["id"],
    title: moments[0]!.text,
    created: moments[0]!.at,
    updated: moments.at(-1)!.at,
    moments: views.toReversed(),
  };
}

test("a desk reopened hours later opens on its map and the follow-up beside it, both whole", async () => {
  await page.viewport(1280, 803);
  const hour = 60 * minute;
  const asked = { notion: Date.now() - 5 * hour, apple: Date.now() - 3 * hour };
  const zephium = asked.apple + 4 * minute;
  native.threads = [
    thread("t-notion", [{ id: "q-notion", text: "notion", at: asked.notion }]),
    thread("t-apple", [
      { id: "q-apple", text: "apple", at: asked.apple },
      { id: "q-zephium", text: "zephium", at: zephium },
    ]),
  ];
  const screen = await openDesk(
    [
      wireSearch({
        id: "q-zephium",
        text: "zephium",
        kind: "other",
        engine: "duckduckgo",
        at: zephium,
      }),
      mapSearchWire({ id: "q-apple", text: "apple", list: TIDES, at: asked.apple }),
      mapSearchWire({
        id: "q-notion",
        text: "notion",
        at: asked.notion,
        list: [dest("n0", 0), dest("n1", 1)],
      }),
    ],
    4,
  );
  const map = () =>
    document.querySelector<HTMLElement>('.work-canvas [aria-label="Map for apple"]');
  await expect.poll(() => map()?.querySelectorAll(".map-piece").length ?? 0).toBeGreaterThan(4);
  const pieces = () => [...map()!.querySelectorAll<HTMLElement>(".map-piece")];
  await expect
    .poll(() => pieces().every((piece) => Number(getComputedStyle(piece).opacity) > 0.99))
    .toBe(true);
  expect(
    document.querySelector('.work-canvas [data-canvas-stop="s:q-apple"][aria-expanded]'),
  ).toBeNull();

  const { zoom } = view();
  expect(zoom).toBeGreaterThanOrEqual(0.6);
  const rect = (element: Element) => element.getBoundingClientRect();
  const drawn = Math.max(...pieces().map((piece) => rect(piece).right));
  const follow = rect(document.querySelector('[data-canvas-stop="s:q-zephium"]')!);
  expect(Math.abs(follow.left - drawn - 96 * zoom)).toBeLessThan(3);

  // The thread open on the desk has no folded line of its own; only earlier ones fold.
  expect(document.querySelector('[data-canvas-stop="tr:t-apple"]')).toBeNull();
  const root = rect(document.querySelector('[data-canvas-stop="s:q-apple"]')!);
  const moment = {
    left: Math.min(root.left, ...pieces().map((piece) => rect(piece).left)),
    right: rect(document.querySelector('[data-canvas-stop="r:q-zephium"]')!).right,
    top: Math.min(root.top, ...pieces().map((piece) => rect(piece).top), follow.top),
    bottom: Math.max(root.bottom, ...pieces().map((piece) => rect(piece).bottom), follow.bottom),
  };
  const box = canvas().getBoundingClientRect();
  // A map showing its dozen pages may reach past the window with its follow-up:
  // the map stands whole and the follow-up starts in view, the rest a pan away.
  expect(moment.left).toBeGreaterThanOrEqual(box.left);
  expect(moment.top).toBeGreaterThanOrEqual(box.top);
  expect(moment.bottom).toBeLessThanOrEqual(box.bottom);
  expect(drawn).toBeLessThanOrEqual(box.right);
  expect(follow.left).toBeLessThan(box.right - 48);
  if (moment.right <= box.right)
    expect(Math.abs(moment.left - box.left - (box.right - moment.right))).toBeLessThan(2);
  screen.unmount();
}, 60_000);

test("a follow-up native joins to a map's thread leaves that map whole, the follow-up beside it", async () => {
  await page.viewport(1280, 803);
  const asked = Date.now() - 20 * minute;
  const apple = mapSearchWire({ id: "q-apple", text: "apple", list: TIDES, at: asked });
  const notion = mapSearchWire({
    id: "q-notion",
    text: "notion",
    at: asked - 60 * minute,
    list: [dest("n0", 0), dest("n1", 1)],
  });
  const first = { id: "q-apple", text: "apple", at: asked };
  native.threads = [
    thread("t-notion", [{ id: "q-notion", text: "notion", at: asked - 60 * minute }]),
    thread("t-apple", [first]),
  ];
  const screen = await openDesk([apple, notion], 4);
  const map = () =>
    document.querySelector<HTMLElement>('.work-canvas [aria-label="Map for apple"]');
  await expect.poll(() => map()?.querySelectorAll(".map-piece").length ?? 0).toBeGreaterThan(4);

  const at = Date.now();
  native.threads = [
    native.threads[0]!,
    thread("t-apple", [first, { id: "q-zephium", text: "zephium", at }]),
  ];
  hold([
    wireSearch({ id: "q-zephium", text: "zephium", kind: "other", engine: "duckduckgo", at }),
    apple,
    notion,
  ]);
  emitNativeEvent("homeChanged", { profile, space });
  await expect
    .poll(() => document.querySelector('[data-canvas-stop="s:q-zephium"]'), { timeout: 10_000 })
    .not.toBeNull();
  await settle(2500);
  const pieces = () => [...(map()?.querySelectorAll<HTMLElement>(".map-piece") ?? [])];
  expect(pieces().length).toBeGreaterThan(4);
  await expect
    .poll(() => pieces().every((piece) => Number(getComputedStyle(piece).opacity) > 0.99))
    .toBe(true);
  const { zoom } = view();
  const drawn = Math.max(...pieces().map((piece) => piece.getBoundingClientRect().right));
  const follow = document
    .querySelector('[data-canvas-stop="s:q-zephium"]')!
    .getBoundingClientRect();
  expect(Math.abs(follow.left - drawn - 96 * zoom)).toBeLessThan(3);
  screen.unmount();
}, 60_000);

test("a follow-up asked at the end of a long thread arrives in view, not off past its right", async () => {
  await page.viewport(1280, 803);
  const asked = Date.now() - 30 * minute;
  const words = ["apple", "apple silicon", "apple m5 benchmarks"];
  const wires = words.map((text, n) =>
    mapSearchWire({
      id: `q-${n}`,
      text,
      at: asked + n * 5 * minute,
      list: n
        ? Array.from({ length: 6 }, (_, k) => dest(`f${n}${k}`, k, { title: `${text} — ${k + 1}` }))
        : TIDES,
    }),
  );
  const moments = words.map((text, n) => ({ id: `q-${n}`, text, at: asked + n * 5 * minute }));
  native.threads = [thread("t-apple", moments)];
  const screen = await openDesk(wires.toReversed(), 4);
  await settle(800);

  const at = Date.now();
  const text = "apple m5 vs m4 battery";
  native.threads = [thread("t-apple", [...moments, { id: "q-new", text, at }])];
  hold([
    mapSearchWire({ id: "q-new", text, at, reading: true, live: true }),
    ...wires.toReversed(),
  ]);
  emitNativeEvent("homeChanged", { profile, space });
  await expect
    .poll(() => document.querySelector('[data-canvas-stop="s:q-new"]'), { timeout: 10_000 })
    .not.toBeNull();
  const list = Array.from({ length: 6 }, (_, k) =>
    dest(`n${k}`, k, { title: `${text} — ${k + 1}` }),
  );
  for (const change of [destinations(2, list), ended(3)]) {
    emitNativeEvent("homeMapChanged", { map: "map-q-new", search: "q-new", change });
    await settle(300);
  }
  await settle(2500);
  const room = canvas().getBoundingClientRect();
  const outside = (element: Element) => {
    const box = element.getBoundingClientRect();
    return (
      box.left < room.left - 1 ||
      box.right > room.right + 1 ||
      box.top < room.top - 1 ||
      box.bottom > room.bottom + 1
    );
  };
  expect(outside(document.querySelector('[data-canvas-stop="s:q-new"]')!), "its head").toBe(false);
  const map = document.querySelector(`.work-canvas [aria-label="Map for ${text}"]`);
  const pieces = [...(map?.querySelectorAll(".map-piece") ?? [])];
  expect(pieces.length).toBeGreaterThan(3);
  expect(pieces.filter(outside).length, "its map's pieces out of view").toBe(0);
  screen.unmount();
}, 60_000);

/** Everything drawn on the desk, in the window's pixels. */
function drawnBounds(within: string) {
  const boxes = [...document.querySelectorAll<HTMLElement>(within)]
    .flatMap((node) => [node, ...node.querySelectorAll<HTMLElement>("*")])
    .map((node) => node.getBoundingClientRect())
    .filter((box) => box.width > 0 && box.height > 0);
  return {
    left: Math.min(...boxes.map((box) => box.left)),
    top: Math.min(...boxes.map((box) => box.top)),
    right: Math.max(...boxes.map((box) => box.right)),
    bottom: Math.max(...boxes.map((box) => box.bottom)),
  };
}

for (const [width, height] of [
  [1280, 803],
  [1680, 1000],
] as const)
  test(`Fit to Content holds the open map whole between the field and the island, ${width}`, async () => {
    await page.viewport(width, height);
    const screen = await openDesk(searches());
    emitNativeEvent("uiCommand", "desk.fit");
    await settle(1600);
    const room = canvas().getBoundingClientRect();
    const dock = document
      .querySelector<HTMLElement>(".switch[data-field-dock]")!
      .getBoundingClientRect();
    const island = document.querySelector<HTMLElement>("[data-island]")!.getBoundingClientRect();
    await expect
      .poll(() => document.querySelectorAll(".work-canvas .map-piece").length)
      .toBeGreaterThan(4);
    const drawn = drawnBounds(
      `.work-canvas .svelte-flow__node[data-id="desk-search:q-${QUERIES.length}"]`,
    );
    await page.screenshot({ path: `../../../../../target/desk-fit/fit-${width}.png` });
    expect(drawn.top).toBeGreaterThanOrEqual(dock.bottom);
    expect(drawn.left).toBeGreaterThanOrEqual(room.left);
    expect(drawn.right).toBeLessThanOrEqual(room.right);
    expect(drawn.bottom).toBeLessThanOrEqual(island.top);
    screen.unmount();
  });

for (const [width, height] of [
  [900, 600],
  [1000, 560],
] as const)
  test(`Fit holds a map too big to arrive whole inside the field, the island and the window, ${width}`, async () => {
    await page.viewport(width, height);
    const screen = await openDesk([
      mapSearchWire({ id: "q-big", text: "how tides work", at: BASE, list: TIDES }),
      mapSearchWire({
        id: "q-small",
        text: "linear changelog",
        at: BASE - 10 * minute,
        list: [dest("s0", 0), dest("s1", 1)],
      }),
    ]);
    emitNativeEvent("uiCommand", "desk.fit");
    await settle(1600);
    const room = canvas().getBoundingClientRect();
    const dock = document
      .querySelector<HTMLElement>(".switch[data-field-dock]")!
      .getBoundingClientRect();
    const island = document.querySelector<HTMLElement>("[data-island]")!.getBoundingClientRect();
    const drawn = drawnBounds('.work-canvas .svelte-flow__node[data-id="desk-search:q-big"]');
    expect(drawn.top).toBeGreaterThanOrEqual(dock.bottom);
    expect(drawn.left).toBeGreaterThanOrEqual(room.left);
    expect(drawn.right).toBeLessThanOrEqual(room.right);
    expect(drawn.bottom).toBeLessThanOrEqual(island.top);
    screen.unmount();
  });

async function throughSettings() {
  emitNativeEvent("uiCommand", "browser.settings");
  await expect.poll(() => document.querySelector(".work-canvas")).toBeNull();
  await settle(600);
  const tab = tabs.activeTab()!;
  emitNativeEvent("browserReturn", {
    projection_revision: tab.projection_revision,
    profile: { id: profile, name: "Personal", kind: "default" },
    spaces: [spaceFixture(space, "Personal")],
    active_space_id: space,
    selected_desk_id: desk.id,
    nodes: [],
    tabs: [tab],
    active: tab.id,
    split_group: null,
    home: true,
  });
  await settle(100);
  emitNativeEvent("uiCommand", "browser.return");
  await expect
    .poll(() => document.querySelectorAll(".work-canvas .map-piece").length, { timeout: 10_000 })
    .toBeGreaterThan(4);
  await settle(1800);
}

for (const moved of [true, false])
  test(`back on the desk from Settings, the camera stands exactly where it was${moved ? ", moved by the person" : ""}`, async () => {
    await page.viewport(1280, 803);
    const hour = 60 * minute;
    native.threads = [
      thread("t-notion", [{ id: "q-notion", text: "notion", at: Date.now() - 5 * hour }]),
      thread("t-apple", [{ id: "q-apple", text: "apple", at: Date.now() - 3 * hour }]),
    ];
    const screen = await openDesk(
      [
        mapSearchWire({ id: "q-apple", text: "apple", list: TIDES, at: Date.now() - 3 * hour }),
        mapSearchWire({
          id: "q-notion",
          text: "notion",
          at: Date.now() - 5 * hour,
          list: [dest("n0", 0), dest("n1", 1)],
        }),
      ],
      4,
    );
    if (moved) {
      const box = canvas().getBoundingClientRect();
      await pinch({ x: box.left + box.width * 0.6, y: box.top + box.height * 0.5 }, 6, 6);
      await scroll(-120, 140);
      await settle(900);
    }
    const left = view();
    await throughSettings();
    const back = view();
    expect(Math.abs(back.x - left.x)).toBeLessThan(1);
    expect(Math.abs(back.y - left.y)).toBeLessThan(1);
    expect(Math.abs(back.zoom - left.zoom)).toBeLessThan(0.001);
    screen.unmount();
  }, 60_000);
