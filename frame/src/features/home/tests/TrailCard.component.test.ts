import { afterEach, expect, test, vi } from "vitest";
import { page } from "vitest/browser";
import { cleanup, render } from "vitest-browser-svelte";
import "$styles/global.css";
import { threads, type HomeModel, type LedgerEntry, type ThreadView } from "$domain/home";
import type { MomentView, ThreadView as NativeThread } from "$shared/ipc/bindings";
import { resultsPicture, sitePicture } from "$shared/testing/home-pictures";
import type { HomeTop } from "../lib/context";
import type { HomeNode } from "../lib/layout";
import { spine, TRAIL } from "../lib/spine";
import SpineStage from "./SpineStage.svelte";
import * as fixture from "./fixtures";
import { iconImage, pictured } from "./pictures";

vi.mock("$shared/ipc/bindings", async () => {
  const { mockBindings } = await import("$shared/testing/bindings");
  return mockBindings({});
});

const shots = "../../../../../target/look/spine";
afterEach(() => {
  cleanup();
  document.documentElement.dataset.theme = "dark";
});

function top(activate: (stop: string) => void = () => {}): HomeTop {
  return {
    intent: () => {},
    activate,
    fold: () => {},
    select: () => {},
    selected: () => false,
    hover: () => {},
    lit: () => false,
    arrived: () => false,
    icon: (ref) => (ref ? iconImage(ref) : null),
    mark: () => null,
    saved: () => null,
    elements: null,
    measure: () => {},
    map: null,
    ledger: async (moment) => LEDGER[moment] ?? null,
  };
}

/** What native recorded for the stripe search: its engine and one cookieless read. */
const LEDGER: Record<string, readonly LedgerEntry[]> = {
  "q-payments": [
    { host: "google.com", kind: "engine" },
    { host: "stripe.com", kind: "cookieless_read" },
  ],
};

/** Native's thread for these moments, each a follow-up of the one before. */
function joined(id: string, ids: readonly string[]): NativeThread[] {
  const moments = ids.map((one, index): MomentView => ({
    id: one,
    kind: "search",
    query: one,
    engine: null,
    agent: null,
    at: index + 1,
    map_ref: null,
    result_ref: null,
    source_moment: index ? ids[index - 1]! : null,
    pages: [],
    contacted_hosts: one === "q-payments" ? 2 : 0,
  }));
  return [
    {
      id: id as NativeThread["id"],
      title: ids[0]!,
      created: 1,
      updated: ids.length,
      moments: moments.toReversed(),
    },
  ];
}

const ref = (host: string) => ({ origin: host, revision: "1" });
const page_ = (id: string, title: string, host: string, frame: string | null = null) => ({
  id,
  moment: "m",
  title,
  host,
  icon: ref(host),
  frame: frame ?? sitePicture(host, title),
  live: false,
});

/** Every state a card can be in, built from a real thread so its ledger answers. */
function states(): ThreadView[] {
  const [base] = threads.deskThreads(
    fixture.home([fixture.stripe()]),
    joined("t-stripe", ["q-payments"]),
  ).threads;
  const moment = base!.moments[0]!;
  const thread = (
    id: string,
    title: string,
    shape: Partial<ThreadView["moments"][number]> = {},
    count = 1,
  ): ThreadView => ({
    ...base!,
    id,
    title,
    moments: [
      { ...moment, query: title, ...shape },
      ...(count > 1 ? [{ ...moment, id: `${moment.id}-2`, query: title, pages: [] }] : []),
    ],
  });
  return [
    thread("loading", "best espresso grinder under 300", {
      state: "reading",
      pages: [],
      finding: null,
    }),
    thread("bare", "how tides work", {
      pages: [],
      finding: "NOAA · Tides and water levels",
      results: resultsPicture("tides", "bing", "how tides work", [
        { title: "Tides and water levels", host: "oceanservice.noaa.gov" },
        { title: "Tide", host: "en.wikipedia.org" },
      ]),
    }),
    thread("one", "stripe pricing", {
      pages: [page_("p1", "Pricing & fees | Stripe", "stripe.com")],
    }),
    thread(
      "failed",
      "figma dev mode",
      {
        pages: [
          page_("f1", "Dev Mode | Figma", "figma.com", "data:image/png;base64,AAAA"),
          page_("f2", "Figma for developers", "github.com"),
        ],
      },
      2,
    ),
    thread("three", "notion vs obsidian for research notes", {
      pages: [
        page_("n1", "Notion – Your connected workspace", "notion.com"),
        page_("n2", "Obsidian - Sharpen your thinking", "obsidian.md"),
        page_("n3", "Notion vs Obsidian, a year in", "reddit.com"),
      ],
    }),
    thread(
      "long",
      "a very long question someone pasted in whole about how to configure the vercel edge runtime with a custom domain and preview branches that never seem to resolve",
      {
        pages: [
          page_("l1", "Edge Runtime", "vercel.com"),
          page_("l2", "Custom domains", "vercel.com"),
          page_("l3", "Preview deployments", "vercel.com"),
          page_("l4", "Issue #4821", "github.com"),
        ],
        finding:
          "vercel.com · Edge Runtime: an extremely long finding line that must stay on one line",
      },
    ),
    thread("rtl", "أفضل مطحنة قهوة للإسبريسو", {
      pages: [page_("r1", "مطاحن القهوة", "seriouseats.com")],
      finding: "seriouseats.com · أفضل مطاحن القهوة لعام ٢٠٢٦",
    }),
  ];
}

function grid(list: ThreadView[], current = "one"): readonly HomeNode[] {
  return list.map((thread, index) => ({
    kind: "trail" as const,
    id: `tr:${thread.id}`,
    box: {
      x: (index % 4) * (TRAIL.width + TRAIL.gap),
      y: Math.floor(index / 4) * (TRAIL.height + TRAIL.gap),
      width: TRAIL.width,
      height: TRAIL.height,
    },
    thread,
    current: thread.id === current,
  }));
}

const settle = () => new Promise((done) => setTimeout(done, 600));

test("a trail card says each of its states and reopens its thread from a click", async () => {
  await page.viewport(1200, 640);
  const activate = vi.fn();
  const screen = await render(SpineStage, { nodes: grid(states()), top: top(activate) });
  const opens = [...screen.container.querySelectorAll<HTMLElement>(".open")];
  expect(opens).toHaveLength(7);
  expect(opens[0]!.getAttribute("aria-busy")).toBe("true");
  expect(opens[0]!.querySelector(".loading")).not.toBeNull();
  await expect.poll(() => opens[1]!.querySelector(".well .results canvas")).not.toBeNull();
  expect(opens[1]!.querySelector(".well .badge")).not.toBeNull();
  expect(opens[2]!.getAttribute("aria-current")).toBe("true");
  expect(opens[2]!.querySelectorAll(".frame")).toHaveLength(1);
  expect(opens[4]!.querySelectorAll(".frame")).toHaveLength(3);
  expect(opens[5]!.querySelectorAll(".frame")).toHaveLength(4);
  expect(opens[3]!.textContent).toContain("2 searches");
  const question = opens[5]!.querySelector<HTMLElement>(".question")!;
  expect(question.scrollHeight).toBeGreaterThan(question.clientHeight);
  expect(opens[6]!.querySelector(".question")!.getAttribute("dir")).toBe("auto");
  for (const open of opens) expect(open.scrollWidth).toBeLessThanOrEqual(TRAIL.width);
  // A frame that cannot be decoded falls back to the site's own mark.
  await expect
    .poll(() => opens[3]!.querySelectorAll(".frame .face").length, { timeout: 4000 })
    .toBeGreaterThan(0);
  opens[1]!.click();
  expect(activate).toHaveBeenCalledWith("tr:bare");
});

test("a card shows only its newest moment's results, never an earlier engine's frame", async () => {
  await page.viewport(800, 600);
  const [base] = threads.deskThreads(
    fixture.home([fixture.stripe()]),
    joined("t-stripe", ["q-payments"]),
  ).threads;
  const moment = base!.moments[0]!;
  const google = resultsPicture("tides", "google", "how tides work", [
    { title: "Tide", host: "en.wikipedia.org" },
  ]);
  const thread = (newest: string | null): ThreadView => ({
    ...base!,
    id: "mixed",
    moments: [
      { ...moment, engine: "google", pages: [], results: google },
      { ...moment, id: `${moment.id}-2`, engine: "bing", pages: [], results: newest },
    ],
  });
  const screen = await render(SpineStage, { nodes: grid([thread(null)], ""), top: top() });
  const card = screen.container.querySelector<HTMLElement>(".open")!;
  await expect.poll(() => card.querySelector(".well .results .face")).not.toBeNull();
  await new Promise((done) => setTimeout(done, 300));
  expect(card.querySelector(".well .results canvas")).toBeNull();
  expect(card.querySelector(".well .badge")).toBeNull();
  cleanup();

  const own = resultsPicture("tides", "bing", "how tides work", [
    { title: "Tide", host: "en.wikipedia.org" },
  ]);
  const shown = await render(SpineStage, { nodes: grid([thread(own)], ""), top: top() });
  const kept = shown.container.querySelector<HTMLElement>(".open")!;
  await expect.poll(() => kept.querySelector(".well .results canvas")).not.toBeNull();
  expect(kept.querySelector(".well .badge")).not.toBeNull();
});

test("the ledger line opens the hosts contacted, and Esc closes it", async () => {
  await page.viewport(800, 600);
  const [thread] = threads.deskThreads(
    fixture.home([fixture.stripe()]),
    joined("t-stripe", ["q-payments"]),
  ).threads;
  const activate = vi.fn();
  const screen = await render(SpineStage, { nodes: grid([thread!], ""), top: top(activate) });
  const line = screen.container.querySelector<HTMLButtonElement>(".contacted button")!;
  expect(line.textContent).toMatch(/Contacted \d+ sites?, no cookies/u);
  line.click();
  await expect
    .poll(() => screen.container.querySelectorAll(".ledger .row").length)
    .toBeGreaterThan(0);
  expect(screen.container.querySelector(".ledger")!.textContent).toContain("stripe.com");
  expect(activate).not.toHaveBeenCalled();
  expect(line.getAttribute("aria-expanded")).toBe("true");
  window.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape" }));
  await expect.poll(() => screen.container.querySelector(".ledger")).toBeNull();
});

test("right-click or the menu key asks where to move the thread, and nothing moves yet", async () => {
  await page.viewport(1200, 640);
  const { desks } = await import("$domain/desks");
  vi.spyOn(desks, "current", "get").mockReturnValue({ id: "desk-a" } as never);
  const ask = vi.spyOn(desks, "askMove").mockImplementation(() => {});
  const list = states();
  const screen = await render(SpineStage, { nodes: grid(list), top: top() });
  const opens = [...screen.container.querySelectorAll<HTMLElement>(".open")];
  opens[2]!.dispatchEvent(
    new MouseEvent("contextmenu", { bubbles: true, cancelable: true, clientX: 300, clientY: 200 }),
  );
  expect(ask).toHaveBeenLastCalledWith({
    from: "desk-a",
    items: list[2]!.id.startsWith("t:")
      ? list[2]!.moments.map((moment) => ({ kind: "moment", moment: moment.id }))
      : [{ kind: "thread", thread: list[2]!.id }],
    label: list[2]!.title,
    at: { x: 300, y: 200 },
  });
  opens[2]!.dispatchEvent(new KeyboardEvent("keydown", { key: "ContextMenu", bubbles: true }));
  expect(ask).toHaveBeenCalledTimes(2);
  vi.restoreAllMocks();
});

for (const theme of ["light", "dark"])
  test(`trail card states, ${theme}`, async () => {
    await page.viewport(1200, 640);
    document.documentElement.dataset.theme = theme;
    document.documentElement.dataset.material = "none";
    await render(SpineStage, { nodes: grid(states()), top: top() });
    await settle();
    await page.screenshot({ path: `${shots}/cards-${theme}.png` });
  });

/** A desk of several threads: earlier ones on the spine, the newest open under its card. */
function desk(
  model: HomeModel,
  view: { current?: string; overview?: boolean } = {},
  native: readonly NativeThread[] | null = null,
) {
  const all = threads.deskThreads(model, native).threads;
  return spine([model.today, ...model.earlier], {
    expanded: new Set(),
    shown: new Set(),
    open: [],
    lead: null,
    marked: null,
    threads: all,
    current: view.current ?? null,
    overview: view.overview ?? false,
  }).nodes;
}

const scenes: Record<string, () => readonly HomeNode[]> = {
  desk: () => desk(pictured(fixture.openedPages())),
  several: () => desk(pictured(fixture.today())),
  reopened: () => {
    const model = pictured(fixture.today());
    const first = threads.deskThreads(model, null).threads[0]!.id;
    return desk(model, { current: first });
  },
  overview: () => desk(pictured(fixture.today()), { overview: true }),
  followup: () => {
    const model = pictured(fixture.home([fixture.raycast(), fixture.stripe(), fixture.grinders()]));
    return desk(model, { current: "t-follow" }, joined("t-follow", ["q-grinders", "q-payments"]));
  },
};

for (const [scene, nodes] of Object.entries(scenes))
  for (const theme of ["light", "dark"])
    test(`spine ${scene}, ${theme}`, async () => {
      await page.viewport(1440, 900);
      document.documentElement.dataset.theme = theme;
      document.documentElement.dataset.material = "none";
      const drawn = nodes();
      const wide = Math.max(...drawn.map((node) => node.box.x + node.box.width));
      const left = Math.min(...drawn.map((node) => node.box.x));
      await render(SpineStage, {
        nodes: drawn,
        top: top(),
        scale: Math.min(1, 1360 / (wide - left)),
      });
      await settle();
      await page.screenshot({ path: `${shots}/${scene}-${theme}.png` });
    });
