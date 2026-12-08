import { afterEach, expect, test, vi } from "vitest";
import { page, userEvent } from "vitest/browser";
import { cleanup, render } from "vitest-browser-svelte";
import "$styles/global.css";
import { threads, type HomeModel, type LedgerEntry, type ThreadView } from "$domain/home";
import type { MomentView, ThreadView as NativeThread } from "$shared/ipc/bindings";
import { resultsPicture, sitePicture } from "$shared/testing/home-pictures";
import type { HomeTop } from "../lib/context";
import type { HomeNode } from "../lib/layout";
import { FLOW, foldedOrder, openRun } from "$shared/canvas";
import { spine } from "../lib/spine";
import SpineStage from "./SpineStage.svelte";
import * as fixture from "./fixtures";
import { iconImage, pictured } from "./pictures";

vi.mock("$shared/ipc/bindings", async () => {
  const { mockBindings } = await import("$shared/testing/bindings");
  return mockBindings({ workReleaseMemory: async () => true });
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
      x: (index % 4) * (FLOW.stack.width + FLOW.gap),
      y: Math.floor(index / 4) * (FLOW.stack.height + FLOW.gap),
      ...FLOW.stack,
    },
    thread,
    current: thread.id === current,
  }));
}

const settle = () => new Promise((done) => setTimeout(done, 600));

test("a stack shows where the work ended, its question and page count, and a click reopens it", async () => {
  await page.viewport(1200, 640);
  const activate = vi.fn();
  const screen = await render(SpineStage, { nodes: grid(states()), top: top(activate) });
  const opens = [...screen.container.querySelectorAll<HTMLElement>(".open")];
  const foot = (index: number) => opens[index]!.querySelector(".foot")!.textContent ?? "";
  expect(opens).toHaveLength(7);
  expect(opens[0]!.getAttribute("aria-busy")).toBe("true");
  expect(foot(0)).toContain("Reading");
  expect(foot(1)).toContain("NOAA · Tides and water levels");
  expect(opens[2]!.getAttribute("aria-current")).toBe("true");
  expect(foot(2)).toMatch(/stripe\.com\s*· 1 page$/u);
  expect(foot(3)).toMatch(/github\.com\s*· 2 pages$/u);
  expect(foot(4)).toMatch(/reddit\.com\s*· 3 pages$/u);
  expect(foot(5)).toMatch(/github\.com\s*· 4 pages$/u);
  // Every stack has its picture or a quiet face, and the edges of the pages under it.
  for (const open of opens) expect(open.querySelector(".sheet")).not.toBeNull();
  for (const open of opens) expect(open.querySelector(".face")?.textContent?.trim() ?? "").toBe("");
  for (const trail of screen.container.querySelectorAll(".trail"))
    expect(trail.querySelectorAll(".edge")).toHaveLength(2);
  const question = opens[5]!.querySelector<HTMLElement>(".question")!;
  expect(question.clientHeight).toBeLessThanOrEqual(2 * 18 + 1);
  expect(question.scrollHeight).toBeGreaterThan(question.clientHeight);
  expect(opens[6]!.querySelector(".question")!.getAttribute("dir")).toBe("auto");
  for (const open of opens) expect(open.scrollWidth).toBeLessThanOrEqual(FLOW.stack.width);
  opens[1]!.click();
  expect(activate).toHaveBeenCalledWith("tr:bare");
});

test("resting on a stack spreads its pages beside it, and leaving folds them away", async () => {
  await page.viewport(1200, 640);
  const screen = await render(SpineStage, { nodes: grid(states()), top: top() });
  const trails = [...screen.container.querySelectorAll<HTMLElement>(".trail")];
  expect(screen.container.querySelector(".peek")).toBeNull();
  await userEvent.hover(trails[4]!);
  await expect.poll(() => screen.container.querySelectorAll(".peek .peeked").length).toBe(3);
  expect(screen.container.querySelector(".peek")!.getAttribute("aria-label")).toBe(
    "Pages in notion vs obsidian for research notes",
  );
  await userEvent.hover(document.body, { position: { x: 4, y: 620 } });
  await expect.poll(() => screen.container.querySelector(".peek")).toBeNull();
  // A stack with no pages has nothing to spread.
  await userEvent.hover(trails[1]!);
  await new Promise((done) => setTimeout(done, 500));
  expect(screen.container.querySelector(".peek")).toBeNull();
});

test("a fold with no pages yet stands by its newest search's engine, never an earlier one's", async () => {
  await page.viewport(800, 600);
  const [base] = threads.deskThreads(
    fixture.home([fixture.stripe()]),
    joined("t-stripe", ["q-payments"]),
  ).threads;
  const moment = base!.moments[0]!;
  const thread: ThreadView = {
    ...base!,
    id: "mixed",
    moments: [
      { ...moment, engine: "google", pages: [] },
      { ...moment, id: `${moment.id}-2`, engine: "bing", pages: [] },
    ],
  };
  const screen = await render(SpineStage, { nodes: grid([thread], ""), top: top() });
  const marks = [...screen.container.querySelectorAll<HTMLImageElement>(".open .engine-mark")];
  expect(marks).toHaveLength(1);
  expect(marks[0]!.src).toContain("bing");
});

test("the open thread's line names the sites it contacted; the list opens below and Esc closes it", async () => {
  await page.viewport(800, 600);
  const [thread] = threads.deskThreads(
    fixture.home([fixture.stripe()]),
    joined("t-stripe", ["q-payments"]),
  ).threads;
  const activate = vi.fn();
  const folded = await render(SpineStage, { nodes: grid([thread!], ""), top: top(activate) });
  expect(folded.container.querySelector(".contacted")).toBeNull();
  cleanup();
  const screen = await render(SpineStage, {
    nodes: grid([thread!], thread!.id),
    top: top(activate),
  });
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

test("right-click or the menu key asks where to move the run, and nothing moves yet", async () => {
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
    items: list[2]!.moments.map((moment) => ({ kind: "moment", moment: moment.id })),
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

/** A desk of several runs: one open, the newest unless one is picked, every other its stack. */
function desk(
  model: HomeModel,
  view: { picked?: string; overview?: boolean } = {},
  native: readonly NativeThread[] | null = null,
) {
  const all = threads.deskThreads(model, native).threads;
  const runs = all.flatMap((thread) =>
    thread.moments.map((moment) => ({ key: moment.id, at: moment.at })),
  );
  const run = view.overview ? null : openRun(runs, view.picked ?? null);
  return spine([model.today, ...model.earlier], {
    expanded: new Set(),
    shown: new Set(),
    open: [],
    lead: null,
    marked: null,
    threads: all,
    run,
    folded: foldedOrder(runs, run),
    overview: view.overview ?? false,
  }).nodes;
}

const scenes: Record<string, () => readonly HomeNode[]> = {
  desk: () => desk(pictured(fixture.openedPages())),
  several: () => desk(pictured(fixture.today())),
  reopened: () => {
    const model = pictured(fixture.today());
    const first = threads.deskThreads(model, null).threads[0]!.moments[0]!.id;
    return desk(model, { picked: first });
  },
  overview: () => desk(pictured(fixture.today()), { overview: true }),
  followup: () => {
    const model = pictured(fixture.home([fixture.raycast(), fixture.stripe(), fixture.grinders()]));
    return desk(model, {}, joined("t-follow", ["q-grinders", "q-payments"]));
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
