import { afterEach, beforeAll, beforeEach, expect, test, vi } from "vitest";
import { flushSync } from "svelte";
import { page, userEvent } from "vitest/browser";
import { cleanup, render } from "vitest-browser-svelte";
import "$styles/global.css";
import { init as showing } from "$session/home-show.svelte";
import { opened } from "$shared/testing/home-wire";
import { emitNativeEvent } from "$shared/testing/native-events";
import {
  dest,
  glanced,
  glanceFailed,
  mapSearchWire,
  reading,
  readingEvent,
  TIDES,
} from "$shared/testing/map-wire";
import { desks } from "$domain/desks";
import HomeFrame from "../components/HomeFrame.svelte";

const harness = vi.hoisted(() => ({
  searches: [] as unknown[],
  calls: [] as unknown[][],
  desk: null as unknown,
}));

vi.mock("$shared/ipc/bindings", async () => {
  const { mockBindings } = await import("$shared/testing/bindings");
  const { snapshot } = await import("$shared/testing/home-wire");
  const call =
    (name: string, answer: unknown = { accepted: true, refusal: null }) =>
    async (...args: unknown[]) => {
      harness.calls.push([name, ...args]);
      return answer as never;
    };
  return mockBindings({
    workReleaseMemory: async () => true,
    homeSnapshot: async () =>
      ({ ...snapshot(harness.searches as never), desk: harness.desk }) as never,
    homeOpenTarget: call("open"),
    homeOpenResults: call("results"),
    homeRetryResults: call("retryResults"),
    homeFocusSearch: call("focus"),
    homeForgetSearch: call("forget"),
    homeOpenTargetBehind: call("behind"),
    homeMapRead: call("read"),
    homeMapGlance: call("glance", null),
    homeMapReadingImage: call("image", null),
    homeKeepDestination: call("keep", { kind: "applied" }),
  });
});
vi.mock("$domain/operations", async (actual) => ({
  ...(await actual<object>()),
  settle: vi.fn(async (pending: Promise<unknown>) => {
    await pending;
    return { outcome: "applied", disposition: null };
  }),
}));
vi.mock("$domain/tabs", () => ({
  tabs: {
    profile: () => ({ id: "profile-a" }),
    activeSpaceId: () => "space-a",
    activeId: () => null,
    tabs: () => [{ id: "t1", title: "NOAA", url: "https://noaa.gov/" }],
    activate: (id: string) => harness.calls.push(["activate", id]),
  },
}));

beforeAll(async () => {
  await showing();
});
beforeEach(() => {
  harness.searches = [];
  harness.desk = null;
  harness.calls = [];
});
afterEach(() => cleanup());

const NOW = Date.now();
const READING_EVENT = "zephium:home-map-reading";
const stop = (id: string) =>
  document.querySelector<HTMLElement>(`[data-canvas-stop="${CSS.escape(id)}"]`);
const d = (id: string, search = "q-tides") => `d:${search}/${id}`;
const named = (name: string) => harness.calls.filter((call) => call[0] === name);
const card = () => document.querySelector<HTMLElement>(".map-layer .card");
const dialog = () => document.querySelector<HTMLElement>('[role="dialog"]');
const wait = (ms: number) => new Promise((done) => setTimeout(done, ms));

async function mount(searches: unknown[]) {
  harness.searches = searches;
  await page.viewport(1440, 900);
  const screen = await render(HomeFrame, {});
  await expect
    .poll(() => document.querySelector("[data-canvas-stop]"), { timeout: 10_000 })
    .toBeTruthy();
  return screen;
}

const settled = (shape: Parameters<typeof mapSearchWire>[0] = {}) =>
  mapSearchWire({
    at: NOW,
    list: TIDES,
    glances: [
      glanced(3, "noaa", { text: "Tide predictions and water levels for every station." }),
      glanced(4, "britannica", {
        facts: [{ kind: "date", which: "published", date: "2026-03-04" }],
      }),
      glanceFailed(5, "khan", "unreadable"),
      glanced(6, "yt1", { picture: true, facts: [{ kind: "duration", seconds: 754 }] }),
    ],
    marks: { yt1: { picture: "zephium-image://yt1" } },
    ...shape,
  });

/** A page opened from the map folds its results behind one handle; this brings them back. */
async function showResults(search = "q-tides") {
  await expect.poll(() => stop(`h:${search}`)).toBeTruthy();
  stop(`h:${search}`)!.click();
  await expect.poll(() => stop(d("noaa", search))).toBeTruthy();
}
const pathPage = (search = "q-tides") =>
  document.querySelector<HTMLElement>(`[data-canvas-stop^="p:${search}/"]`);

test("destinations draw their states and screen reader names", async () => {
  await mount([settled({ pages: [opened("noaa", "NOAA", "noaa.gov", "t1")] })]);
  await showResults();
  const lead = stop(d("noaa"))!;
  expect(lead.closest('[role="group"]')!.getAttribute("aria-label")).toBe("Official site, 1 page");
  expect(lead.getAttribute("aria-label")).toMatch(/open now$/u);
  expect(lead.querySelector(".state")?.textContent).toBe("Open");
  expect(lead.textContent).toContain("Tides and water levels");
  const failed = stop(d("khan"))!;
  expect(failed.textContent).not.toContain("No preview");
  expect(failed.querySelector(".tile")).toBeNull();
  expect(stop(d("britannica"))!.getAttribute("aria-label")).toBe(
    "Tide | Definition, causes and types, Britannica, Article",
  );
  const branches = [...document.querySelectorAll('[role="group"]')].map((one) =>
    one.getAttribute("aria-label"),
  );
  expect(branches).toContain("Videos, 2 pages");
  const waiting = Number(
    document.querySelector(".rest .more")?.textContent?.match(/\d+/u)?.[0] ?? 0,
  );
  expect(document.querySelectorAll(".destination").length + waiting).toBe(TIDES.length);
});

test("a map still reading says so and a failed one offers its way on", async () => {
  await mount([mapSearchWire({ at: NOW, reading: true, live: true })]);
  await expect
    .poll(() => stop("s:q-tides")?.closest(".map")?.textContent ?? "")
    .toContain("Reading Google");
  cleanup();
  await mount([mapSearchWire({ at: NOW, reading: true, failure: "challenge" })]);
  const root = stop("s:q-tides")!.closest(".map")!;
  expect(root.textContent).toContain("wants to check you’re a person");
  // The engine's page shows in the moment; with none open here the moment says so calmly.
  const well = root.querySelector<HTMLElement>(".well")!;
  expect(well.textContent).toContain("Google’s page isn’t open here.");
  const press = (words: string) =>
    [...root.querySelectorAll<HTMLButtonElement>("button")]
      .find((one) => one.textContent?.trim() === words)!
      .click();
  press("Open in a tab");
  await expect.poll(() => named("results").length).toBe(1);
  press("Show it here");
  await expect.poll(() => named("retryResults").length).toBe(1);
});

test("the card waits for the pointer to rest, then follows it across", async () => {
  await mount([settled()]);
  await userEvent.hover(stop(d("britannica"))!);
  await wait(120);
  expect(card()).toBeNull();
  await expect.poll(card, { timeout: 1000 }).not.toBeNull();
  expect(card()!.getAttribute("aria-label")).toBe("About Tide | Definition, causes and types");
  await userEvent.hover(stop(d("khan"))!);
  await expect
    .poll(() => card()?.getAttribute("aria-label"), { timeout: 200 })
    .toBe("About Tides explained");
  await userEvent.hover(document.body, { position: { x: 4, y: 880 } });
  await expect.poll(card, { timeout: 1000 }).toBeNull();
});

test("More shows every result and goes to the first it showed", async () => {
  // Past the dozen a map shows at rest, the rest wait behind More.
  const extra = Array.from({ length: 10 }, (_, n) =>
    dest(`tide${n}`, TIDES.length + n, {
      title: `Tide tables for harbour ${n + 1}`,
      site: `Harbour ${n + 1}`,
      host: `harbour${n + 1}.org`,
    }),
  );
  const list = [...TIDES, ...extra];
  await mount([settled({ list })]);
  const more = document.querySelector<HTMLElement>(".more")!;
  expect(more.textContent).toMatch(/^\d+ more results?$/u);
  const shown = (stop: string | null) => !!stop && stop.startsWith("d:");
  const before = new Set(
    [...document.querySelectorAll("[data-canvas-stop]")]
      .map((one) => one.getAttribute("data-canvas-stop"))
      .filter(shown),
  );
  more.click();
  await expect.poll(() => document.querySelectorAll(".destination").length).toBe(list.length);
  expect(document.querySelector(".more")).toBeNull();
  const focused = () =>
    document.activeElement?.closest("[data-canvas-stop]")?.getAttribute("data-canvas-stop") ?? null;
  await expect.poll(() => shown(focused()) && !before.has(focused())).toBe(true);
});

test("Space opens a quick look of the reading and closes it again; Enter opens the page", async () => {
  await mount([settled()]);
  const node = stop(d("britannica"))!;
  node.focus();
  await userEvent.keyboard(" ");
  await expect.poll(() => named("read").length).toBe(1);
  await expect.poll(dialog).not.toBeNull();
  window.dispatchEvent(
    new CustomEvent(READING_EVENT, {
      detail: readingEvent("q-tides", "britannica", reading()),
    }),
  );
  await expect.poll(() => dialog()?.querySelector(".reading h2")?.textContent).toBe("The pull");
  await userEvent.keyboard(" ");
  await expect.poll(dialog).toBeNull();
  stop(d("britannica"))!.focus();
  await userEvent.keyboard("{Enter}");
  await expect
    .poll(() => named("open").at(-1))
    .toEqual(["open", "q-tides", 0, { kind: "destination", id: "britannica" }]);
});

test("a quick look's lead picture that cannot be had closes its slot", async () => {
  await mount([settled()]);
  stop(d("britannica"))!.focus();
  await userEvent.keyboard(" ");
  await expect.poll(dialog).not.toBeNull();
  window.dispatchEvent(
    new CustomEvent(READING_EVENT, {
      detail: readingEvent("q-tides", "britannica", reading({ lead_picture: 0 })),
    }),
  );
  await expect.poll(() => dialog()?.querySelector(".reading h2")?.textContent).toBe("The pull");
  await expect.poll(() => named("image").length).toBeGreaterThan(0);
  expect(dialog()!.querySelector(".image.lead")).toBeNull();
});

test("a quick look that cannot be read says so and still opens the page", async () => {
  await mount([settled()]);
  document.querySelector<HTMLElement>(".more")?.click();
  await expect.poll(() => stop(d("nasa"))).not.toBeNull();
  stop(d("nasa"))!.focus();
  await userEvent.keyboard(" ");
  await expect.poll(dialog).not.toBeNull();
  window.dispatchEvent(
    new CustomEvent(READING_EVENT, {
      detail: readingEvent("q-tides", "nasa", null, "unreadable"),
    }),
  );
  await expect.poll(() => dialog()?.textContent ?? "").toContain("can’t be shown here");
});

test("an open destination comes to the front instead of opening twice", async () => {
  await mount([settled({ pages: [opened("noaa", "NOAA", "noaa.gov", "t1")] })]);
  await showResults();
  stop(d("noaa"))!.click();
  await expect.poll(() => harness.calls).toContainEqual(["activate", "t1"]);
  expect(named("open")).toHaveLength(0);
});

test("a page opened from the map stands on the path, its results folded into one handle", async () => {
  await mount([settled({ pages: [opened("noaa", "NOAA", "noaa.gov", "t1")] })]);
  await expect.poll(() => pathPage()).toBeTruthy();
  const handle = stop("h:q-tides")!;
  expect(handle.textContent).toContain(`${TIDES.length} results`);
  expect(handle.getAttribute("aria-expanded")).toBe("false");
  expect(stop(d("noaa"))).toBeNull();
  expect(pathPage()!.getAttribute("aria-label")).toMatch(/^NOAA, noaa\.gov\. /u);
  pathPage()!.click();
  await expect.poll(() => harness.calls).toContainEqual(["activate", "t1"]);
  handle.click();
  await expect.poll(() => stop(d("noaa"))).toBeTruthy();
  expect(pathPage()).toBeNull();
  expect(stop("h:q-tides")!.getAttribute("aria-expanded")).toBe("true");
  stop("h:q-tides")!.click();
  await expect.poll(() => pathPage()).toBeTruthy();
});

test("a map left for the field folds when the search asked there arrives the same minute", async () => {
  const older = settled({ id: "q-left", at: NOW - 5 * 60_000 });
  await mount([older]);
  await userEvent.hover(stop(d("britannica", "q-left"))!);
  await userEvent.hover(document.body, { position: { x: 4, y: 880 } });
  harness.searches = [
    mapSearchWire({
      id: "q-asked",
      text: "spring tides",
      at: Date.now(),
      list: [dest("moon", 0, { official: true })],
    }),
    older,
  ];
  emitNativeEvent("homeChanged", { profile: "profile-a", space: "space-a" });
  await expect
    .poll(() => stop("s:q-left")?.getAttribute("aria-label"), { timeout: 3000 })
    .toBe("how tides work, folded map. Open to unfold.");
  expect(stop("s:q-asked")?.getAttribute("aria-label")).not.toMatch(/folded map/u);
});

test("a placed map folds into the column under a newer search and unfolds back to its place", async () => {
  const placed = { x: 640, y: 480 };
  desks.connectPlacement(() => ({
    placement: (thing) => ("search" in thing && thing.search === "q-placed" ? placed : undefined),
    things: () => [],
    place: async () => ({ ok: true }),
    tidy: async () => ({ ok: true }),
    add: async () => ({ ok: true }),
    remove: async () => ({ ok: true }),
  }));
  harness.desk = {
    id: "desk-a",
    pages: [],
    pictures_dropped: false,
    held: 0,
    unreadable: 0,
    assets: [],
  };
  try {
    const older = settled({ id: "q-placed", at: NOW - 5 * 60_000 });
    await mount([older]);
    const at = (id: string) => {
      const node = stop(id)?.closest<HTMLElement>(".svelte-flow__node");
      if (!node) return null;
      const position = new DOMMatrix(getComputedStyle(node).transform);
      return { x: position.m41, y: position.m42 };
    };
    await expect.poll(() => at(d("noaa", "q-placed")), { timeout: 3000 }).toEqual(placed);
    harness.searches = [
      mapSearchWire({
        id: "q-frother",
        text: "milk frother reviews",
        at: Date.now(),
        list: [dest("moon", 0, { official: true })],
      }),
      older,
    ];
    emitNativeEvent("homeChanged", { profile: "profile-a", space: "space-a" });
    await expect
      .poll(() => stop("s:q-placed")?.getAttribute("aria-label"), { timeout: 3000 })
      .toBe("how tides work, folded map. Open to unfold.");
    expect(at("s:q-placed")).not.toEqual(placed);
    stop("s:q-placed")!.click();
    await expect.poll(() => at(d("noaa", "q-placed")), { timeout: 3000 }).toEqual(placed);
  } finally {
    desks.connectPlacement(undefined);
  }
});

test("an older map folds to a chip under a newer search and unfolds when asked", async () => {
  // Touches last the document's life, so this map is one no earlier test has touched.
  const older = settled({ id: "q-old", at: NOW - 60_000 });
  const newer = mapSearchWire({
    id: "q-moon",
    text: "moon phases",
    at: NOW,
    list: [dest("moon", 0, { official: true })],
  });
  await mount([newer, older]);
  await expect
    .poll(() => stop("s:q-old")?.getAttribute("aria-label"), { timeout: 3000 })
    .toBe("how tides work, folded map. Open to unfold.");
  const chip = stop("s:q-old")!;
  expect(stop(d("noaa", "q-old"))).toBeNull();
  chip.click();
  await expect.poll(() => stop(d("noaa", "q-old")), { timeout: 3000 }).not.toBeNull();
});

test("a map tile requests pixels only between entering and leaving the observed area", async () => {
  const callbacks = new Map<Element, (visible: boolean) => void>();
  const Original = IntersectionObserver;
  class Observer extends Original {
    constructor(
      private callback: IntersectionObserverCallback,
      options?: IntersectionObserverInit,
    ) {
      super(callback, options);
    }
    override observe(target: Element) {
      if (!target.hasAttribute("data-piece")) return super.observe(target);
      callbacks.set(target, (isIntersecting) => {
        const bounds = target.getBoundingClientRect();
        this.callback(
          [
            {
              target,
              isIntersecting,
              time: performance.now(),
              rootBounds: null,
              boundingClientRect: bounds,
              intersectionRect: isIntersecting ? bounds : new DOMRect(),
              intersectionRatio: isIntersecting ? 1 : 0,
            },
          ],
          this,
        );
      });
    }
  }
  vi.stubGlobal("IntersectionObserver", Observer);
  try {
    await mount([
      settled({
        list: [dest("tile", 0)],
        marks: { tile: { picture: "zephium-preview://localhost/home/profile/search/dest?v=1" } },
      }),
    ]);
    const piece = stop(d("tile"))!.closest<HTMLElement>("[data-piece]")!;
    expect(piece.querySelector(".picture")).not.toBeNull();
    expect(piece.querySelector(".picture img")).toBeNull();
    for (const isIntersecting of [true, false]) {
      flushSync(() => callbacks.get(piece)!(isIntersecting));
      expect(!!piece.querySelector(".picture img")).toBe(isIntersecting);
    }
  } finally {
    cleanup();
    vi.unstubAllGlobals();
  }
});
