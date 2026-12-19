import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { page, userEvent } from "vitest/browser";
import { render } from "vitest-browser-svelte";
import "$styles/global.css";
import { emitNativeEvent } from "$shared/testing/native-events";
import { resourceTestServer } from "$shared/testing/resources/server";
import type { SearchResult, SearchShortcut } from "$shared/ipc/bindings";
import { preferences } from "$domain/preferences";
import { taskSession } from "$domain/resources";
import { loadNewTab } from "$features/newtab";
import { loadNewTabSearch } from "$features/search";
import NewTabLook from "./NewTabLook.svelte";
import { themed } from "./look-bench";

/** A slice of the default shortcuts: the engines and a few sites. */
const SHORTCUTS: SearchShortcut[] = (
  [
    ["google", "Google", ["g", "google"], "https://www.google.com/"],
    ["duckduckgo", "DuckDuckGo", ["d", "ddg", "duckduckgo"], "https://duckduckgo.com/"],
    ["bing", "Bing", ["b", "bing"], "https://www.bing.com/"],
    ["brave", "Brave", ["br", "brave"], "https://search.brave.com/"],
    ["perplexity", "Perplexity", ["pplx", "perplexity"], "https://www.perplexity.ai/"],
    ["chatgpt", "ChatGPT", ["gpt", "chatgpt"], "https://chatgpt.com/"],
    ["claude", "Claude", ["cl", "claude"], "https://claude.ai/"],
    ["wikipedia", "Wikipedia", ["w", "wiki", "wikipedia"], "https://en.wikipedia.org/"],
    ["youtube", "YouTube", ["yt", "youtube"], "https://www.youtube.com/"],
    ["google-maps", "Google Maps", ["gm", "maps"], "https://maps.google.com/"],
    ["github", "GitHub", ["gh", "github"], "https://github.com/"],
    ["reddit", "Reddit", ["r", "reddit"], "https://www.reddit.com/"],
  ] as const
).map(([id, name, keywords, home]) => ({
  id,
  name,
  keywords: [...keywords],
  search_url: `${home}?q={searchTerms}`,
  home_url: home,
  domain: new URL(home).hostname,
  suggestions: null,
  enabled: true,
}));

const native = vi.hoisted(() => ({
  call: vi.fn(),
  search: vi.fn(async (_query: string, _context: unknown) => true),
  settings: {} as Record<string, string>,
  profile: "00000000000000000000000501",
}));

// The new tab is drawn here as on macOS; NewTabMaterial covers Windows' caption band.
vi.mock("$shared/platform", () => ({ IS_MAC: true, IS_WINDOWS: false }));
vi.mock("$shared/ipc/bindings", async () => {
  const { mockBindings } = await import("$shared/testing/bindings");
  return mockBindings({
    captionReplay: async () => {},
    downloadIndicatorRects: async () => false,
    airspaceCuts: async () => false,
    resourceCall: native.call,
    searchShortcutDefaults: async () => SHORTCUTS,
    faviconProbe: async () => true,
    settingGet: async (key: string) => native.settings[key] ?? null,
    newtabSearchContext: async () => ({
      window_id: "window",
      profile_id: native.profile,
      space_id: "space",
      session_id: "newtab:tab:1",
      request_id: "",
    }),
    newtabSearch: native.search,
    newtabRun: async () => ({ accepted: true, operation_id: null }),
    newtabCancel: async () => true,
    timeCall: async () => ({
      kind: "focus_days" as const,
      days: [{ day: 0, seconds: 134 * 60, sessions: 3, completed: 2 }],
    }),
    blockerStats: async () => ({
      status: "ok" as const,
      data: { today: 1284, last7Days: 9120, days: [1100, 1250, 1400, 1310, 1380, 1396, 1284] },
    }),
  });
});
vi.mock("$domain/tabs", () => ({
  tabs: { profile: () => ({ id: native.profile, name: "Alex Rivera", kind: "default" }) },
}));
const ontasks = vi.fn();

// Resolve the public lazy modules with fixture preparation, so sky readiness
// measures image decoding and rendering after cold dev-server transforms.
await Promise.all([loadNewTab(), loadNewTabSearch()]);

// Mid-afternoon on a Monday.
const NOW = new Date(2026, 8, 28, 14, 32);
const day = (offset: number) => {
  const at = new Date(NOW);
  at.setDate(at.getDate() + offset);
  return `${at.getFullYear()}-${String(at.getMonth() + 1).padStart(2, "0")}-${String(at.getDate()).padStart(2, "0")}`;
};

beforeEach(() => {
  vi.useFakeTimers({ toFake: ["Date"] });
  vi.setSystemTime(NOW);
});
afterEach(() => {
  themed("zephium");
  vi.useRealTimers();
  preferences.dispose();
  delete document.documentElement.dataset.theme;
  delete document.documentElement.dataset.material;
});

async function setup(settings: Record<string, string> = {}, due = 3) {
  native.profile = String(BigInt(native.profile) + 1n).padStart(26, "0");
  native.settings = settings;
  native.call.mockImplementation(resourceTestServer(native.profile).call);
  await preferences.init();
  const tasks = taskSession(native.profile, "seed");
  for (let index = 0; index < due; index++)
    await tasks.create({ title: `Task ${index}`, dueDate: day(index === 0 ? -1 : 0) });
  await tasks.create({ title: "Later", dueDate: day(3) });
  await page.viewport(1320, 860);
  const screen = await render(NewTabLook, { ontasks });
  screen.container.style.cssText = "inline-size:1200px;block-size:780px;padding:6px";
  return screen;
}

type Screen = Awaited<ReturnType<typeof setup>>;
/** Every running animation has finished or been cancelled; a cancelled one
 *  rejects its `finished` promise, which is not a failure here. */
const settled = () =>
  Promise.all(
    document.getAnimations().map((animation) => animation.finished.catch(() => undefined)),
  );

/** The sky this theme asks for is decoded and showing. */
async function skied(screen: Screen) {
  const scene = document.documentElement.dataset.theme === "light" ? "day" : "night";
  await expect
    .poll(
      () => screen.container.querySelector(`.newtab[data-scene="${scene}"][data-ready="true"]`),
      { timeout: 8000 },
    )
    .toBeTruthy();
  await settled();
}

async function capture(screen: Screen, name: string) {
  await settled();
  for (const theme of ["dark", "light"]) {
    document.documentElement.dataset.theme = theme;
    screen.container.style.background = "var(--color-canvas)";
    await skied(screen);
    await page
      .elementLocator(screen.container)
      .screenshot({ path: `../../../../../target/newtab/${name}-${theme}.png` });
  }
}

const result = (title: string, kind: SearchResult["kind"] = "tab"): SearchResult => ({
  kind,
  title,
  detail: "rust-lang.org",
  icon: null,
  action: { type: "OpenUrl", url: `https://rust-lang.org/${encodeURIComponent(title)}` },
});

test("the field hangs from the top, and the name and the day stand in the sky", async () => {
  const screen = await setup({ "ui.newtab-clock-format": "12h", "focus.goal": "240" });
  await skied(screen);
  await expect.element(screen.getByRole("img", { name: "Zephium" })).toBeVisible();
  expect(screen.container.querySelector(".time")!.textContent).toBe("2:32 PM");
  await expect.element(screen.getByText("Monday, September 28")).toBeVisible();
  await expect.element(screen.getByRole("combobox")).toHaveFocus();

  const pane = screen.container.querySelector(".newtab")!.getBoundingClientRect();
  const field = screen.container.querySelector(".ui-search")!.getBoundingClientRect();
  expect(field.top - pane.top).toBeLessThan(12);
  // The page is the sky less the notch the field hangs in.
  const ground = screen.container.querySelector<HTMLElement>(".page")!;
  expect(ground.style.clipPath).toMatch(/A ?18 18 0 0 0/u);
  const print = screen.container.querySelector<HTMLCanvasElement>(".sky canvas")!;
  expect(print.width).toBeGreaterThan(0);
  expect(getComputedStyle(print).imageRendering).toBe("pixelated");

  // The figures: what the blocker stopped today, focus time against the
  // day's goal, and what is due, read from Tasks with the overdue one.
  await expect.element(screen.getByText("1,284")).toBeVisible();
  await expect.element(screen.getByText("2h 14m")).toBeVisible();
  await expect.element(screen.getByRole("meter")).toHaveAttribute("aria-valuenow", "134");
  const due = screen.getByRole("button", { name: /Due today 3 1 overdue/u });
  await expect.element(due).toBeVisible();
  expect(pane.bottom - due.element().getBoundingClientRect().bottom).toBe(24);
  await due.click();
  expect(ontasks).toHaveBeenCalledOnce();
  await expect.element(screen.getByRole("button", { name: "Customize New Tab" })).toBeVisible();
  await capture(screen, "rest");

  // Over a material the pane is still the sky; only the window around it
  // shows the desktop.
  document.documentElement.dataset.material = "liquid_glass";
  for (const theme of ["dark", "light"]) {
    document.documentElement.dataset.theme = theme;
    screen.container.style.background =
      "linear-gradient(115deg, #2b1c3a, #c2553f 38%, #e9a26b 52%, #2f6b5e 70%, #10222a)";
    await skied(screen);
    await page
      .elementLocator(screen.container)
      .screenshot({ path: `../../../../../target/newtab/rest-glass-${theme}.png` });
  }
});

test("typing turns the page over to results dropping from the field", async () => {
  const screen = await setup();
  const input = screen.getByRole("combobox");
  await input.fill("rust");
  await vi.waitFor(() => expect(native.search).toHaveBeenCalled());
  const context = native.search.mock.calls.at(-1)![1];
  emitNativeEvent("searchChanged", {
    context: context as never,
    query: "rust",
    completion: null,
    pending: false,
    results: [result("rust", "search"), result("Rust docs"), result("The Rust Book", "history")],
  });
  await expect.element(screen.getByRole("option", { name: /Rust docs/u })).toBeVisible();
  await capture(screen, "search");
});

test("the field's mark opens the engines and shortcuts", async () => {
  const screen = await setup();
  await screen.getByRole("combobox").fill("cats");
  for (const theme of ["dark", "light"]) {
    document.documentElement.dataset.theme = theme;
    screen.container.style.background = "var(--color-canvas)";
    await skied(screen);
    await screen.getByRole("button", { name: "Search engine and shortcuts" }).click();
    await expect.element(page.getByRole("menu")).toBeVisible();
    await settled();
    await page.screenshot({ path: `../../../../../target/newtab/engines-${theme}.png` });
    await userEvent.keyboard("{Escape}");
  }
});

test("a wide sidebar leaves a usable search field in a minimum-size window", async () => {
  const screen = await setup();
  screen.container.style.cssText = "inline-size:680px;block-size:480px;padding:8px";
  const sidebar = screen.container.querySelector<HTMLElement>(".browser-sidebar")!;
  sidebar.style.inlineSize = "460px";
  const input = screen.getByRole("combobox");
  const gear = screen.getByRole("button", { name: "Customize New Tab" });
  await expect.element(gear).toBeVisible();
  await expect.element(input).toBeVisible();
  const field = () => screen.container.querySelector(".field")!.getBoundingClientRect();
  const button = () => gear.element().getBoundingClientRect();
  await expect.poll(() => field().top > button().bottom).toBe(true);

  await input.fill("notes");
  await expect.element(input).toHaveFocus();
  const textBox = input.element();
  const writingWidth =
    textBox.getBoundingClientRect().width - parseFloat(getComputedStyle(textBox).paddingInlineEnd);
  expect(writingWidth).toBeGreaterThan(48);
  const clear = screen.getByRole("button", { name: "Clear search" });
  await expect.element(clear).toBeVisible();
  expect(clear.element().getBoundingClientRect().right).toBeLessThan(field().right);
  await clear.click();
  await expect.element(input).toHaveValue("");
  await input.fill("draft");
  sidebar.style.inlineSize = "180px";
  await expect.poll(() => field().right < button().left && field().top < button().top).toBe(true);
  await expect.element(input).toHaveValue("draft");
  await expect.element(input).toHaveFocus();
});

test("a narrow pane keeps the field inside the page", async () => {
  const screen = await setup({}, 0);
  screen.container.style.inlineSize = "660px";
  await expect.element(screen.getByRole("combobox")).toBeVisible();
  const pane = screen.container.querySelector(".newtab")!.getBoundingClientRect();
  const dock = screen.container.querySelector(".field")!.getBoundingClientRect();
  expect(dock.left).toBeGreaterThan(pane.left);
  expect(dock.right).toBeLessThan(pane.right);
  // Nothing due, and nothing late.
  await expect
    .element(screen.getByRole("button", { name: /Due today 0 Nothing overdue/u }))
    .toBeVisible();
  await capture(screen, "narrow");
});

test.each(["zephium", "paper", "nord", "dracula", "catppuccin"])(
  "the new tab in both modes with %s",
  async (id) => {
    const screen = await setup({ "ui.newtab-clock-format": "12h" });
    await skied(screen);
    themed(id);
    for (const theme of ["dark", "light"]) {
      document.documentElement.dataset.theme = theme;
      screen.container.style.background = "var(--color-canvas)";
      await skied(screen);
      await page
        .elementLocator(screen.container)
        .screenshot({ path: `../../../../../target/look/themes/${id}-${theme}-newtab-page.png` });
    }
  },
);
