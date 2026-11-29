import "$styles/global.css";
import { createRawSnippet } from "svelte";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { cleanup, render } from "vitest-browser-svelte";
import { page } from "vitest/browser";
import { preferences } from "$domain/preferences";
import { retryImage } from "$session/newtab-background.svelte";
import NewTab from "../components/NewTab.svelte";
import { dayDate } from "../lib/clock";

const native = vi.hoisted(() => ({
  settings: {} as Record<string, string>,
  profile: { id: "00000000000000000000000901", kind: "default", name: "Ana Lopes" },
  blocked: vi.fn(),
  time: vi.fn(),
  media: vi.fn(),
}));

vi.mock("$shared/platform", () => ({ IS_MAC: true, IS_WINDOWS: false }));
vi.mock("$domain/tabs", () => ({
  tabs: { profile: () => native.profile, homeOn: () => false },
}));
vi.mock("$domain/resources", async (original) => ({
  ...(await original<Record<string, unknown>>()),
  mediaUrl: native.media,
}));
vi.mock("$domain/tasks", async (original) => ({
  ...(await original<Record<string, unknown>>()),
  ProjectsSession: class {
    counts = { today: 2, overdue: 0 };
    start = async () => {};
    refresh = async () => {};
    dispose = () => {};
  },
}));
vi.mock("$shared/ipc/bindings", async () => {
  const { mockBindings } = await import("$shared/testing/bindings");
  return mockBindings({
    settingGet: async (key) => native.settings[key] ?? null,
    blockerStats: native.blocked,
    timeCall: native.time,
    systemClock24h: async () => true,
  });
});

const NOW = new Date(2026, 10, 29, 20, 5);
const search = createRawSnippet(() => ({ render: () => '<input aria-label="Search" />' }));

async function tab(width = 1280, height = 800) {
  await page.viewport(width, height);
  await preferences.init();
  const screen = await render(NewTab, { search });
  screen.container.style.cssText = `inline-size:${width}px;block-size:${height}px`;
  await expect.poll(() => screen.container.querySelector(".page")).not.toBeNull();
  return screen;
}
const text = (screen: Awaited<ReturnType<typeof tab>>, selector: string) =>
  screen.container.querySelector(selector)?.textContent?.replace(/\s+/gu, " ").trim() ?? null;

beforeEach(() => {
  vi.useFakeTimers({ toFake: ["Date"] });
  vi.setSystemTime(NOW);
  native.settings = {};
  native.profile = { id: "00000000000000000000000901", kind: "default", name: "Ana Lopes" };
  native.blocked
    .mockReset()
    .mockResolvedValue({ status: "ok", data: { today: 12, last7Days: 12, days: [] } });
  native.time.mockReset().mockResolvedValue({ kind: "focus_days", days: [] });
  native.media.mockReset();
  retryImage();
});

afterEach(() => {
  cleanup();
  preferences.dispose();
  vi.useRealTimers();
});

test("a plain page of window material and type: no sky, no picture, the name small beside the field", async () => {
  native.settings = { "ui.newtab-background": "sky" };
  const screen = await tab();
  const section = screen.container.querySelector<HTMLElement>(".newtab")!;
  expect(section.classList).toContain("plain");
  expect(screen.container.querySelector(".sky, canvas, img")).toBeNull();
  expect(native.media).not.toHaveBeenCalled();

  const ground = screen.container.querySelector<HTMLElement>(".page")!;
  const probe = document.createElement("div");
  probe.style.background = "var(--color-page)";
  section.append(probe);
  expect(getComputedStyle(ground).backgroundColor).toBe(getComputedStyle(probe).backgroundColor);
  probe.remove();

  const mark = screen.getByRole("img", { name: "Zephium" }).element() as SVGElement;
  expect(mark.getBoundingClientRect().height).toBe(14);
  const field = screen.container.querySelector<HTMLElement>(".field")!.getBoundingClientRect();
  expect(mark.getBoundingClientRect().right).toBeLessThan(field.left);
});

test("the time stands at 40 % of the page with the date under it", async () => {
  const screen = await tab();
  const time = screen.container.querySelector<HTMLElement>(".time")!;
  expect(getComputedStyle(time).fontSize).toBe("36px");
  expect(getComputedStyle(time).fontWeight).toBe("500");
  expect(getComputedStyle(time).fontVariantNumeric).toBe("tabular-nums");
  await expect.poll(() => time.textContent).toBe("20:05");
  expect(text(screen, ".line")).toBe(dayDate(NOW));
  const line = screen.container.querySelector<HTMLElement>(".line")!.getBoundingClientRect();
  const block = (time.getBoundingClientRect().top + line.bottom) / 2;
  expect(Math.abs(block - 800 * 0.4)).toBeLessThanOrEqual(2);
});

test("the greeting leads the date only for a profile with a name", async () => {
  native.settings = { "ui.newtab-greeting": "true" };
  const named = await tab();
  expect(text(named, ".line")).toBe(`Good evening, Ana · ${dayDate(NOW)}`);
  named.unmount();
  preferences.dispose();

  native.profile = { ...native.profile, name: " " };
  const nameless = await tab();
  expect(text(nameless, ".line")).toBe(dayDate(NOW));
});

test("the day's figures stand along the foot, on the flat ground", async () => {
  const screen = await tab();
  await expect.poll(() => screen.container.querySelectorAll(".figure").length).toBe(3);
  await expect.poll(() => text(screen, ".figure .value")).toBe("12");
  expect(native.blocked).toHaveBeenCalledWith(native.profile.id);
  const figures = screen.container.querySelector<HTMLElement>(".figures")!.getBoundingClientRect();
  expect(800 - figures.bottom).toBe(24);
});

test("a private window shows its promise in place of the figures and reads nothing", async () => {
  native.settings = { "ui.newtab-greeting": "true" };
  native.profile = { ...native.profile, kind: "incognito" };
  const screen = await tab();
  await expect
    .element(screen.getByText("Site data from this window is discarded when it closes."))
    .toBeVisible();
  expect(screen.container.querySelector(".figure")).toBeNull();
  expect(text(screen, ".line")).toBe(dayDate(NOW));
  expect(native.blocked).not.toHaveBeenCalled();
  expect(native.time).not.toHaveBeenCalled();
});

test("a narrow window sets the time smaller and wraps the figures with their names", async () => {
  const screen = await tab(480, 700);
  const time = screen.container.querySelector<HTMLElement>(".time")!;
  expect(getComputedStyle(time).fontSize).toBe("28px");
  expect(screen.container.querySelector(".mark")).toBeNull();
  await expect.poll(() => screen.container.querySelectorAll(".figure").length).toBe(3);
  const figures = [...screen.container.querySelectorAll<HTMLElement>(".figure")];
  expect(new Set(figures.map((one) => one.offsetTop)).size).toBe(2);
  for (const one of figures) {
    expect(one.querySelector<HTMLElement>(".name")!.getBoundingClientRect().width).toBeGreaterThan(
      1,
    );
    expect(one.getBoundingClientRect().right).toBeLessThanOrEqual(480);
  }
});

test("without the clock the time and the date leave, and nothing ticks", async () => {
  native.settings = { "ui.newtab-clock": "false", "ui.newtab-focus": "false" };
  const screen = await tab();
  expect(screen.container.querySelector(".time, .line")).toBeNull();
});
