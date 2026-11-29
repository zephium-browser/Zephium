import { createRawSnippet, flushSync } from "svelte";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { cleanup, render } from "vitest-browser-svelte";
import Desk from "../components/Desk.svelte";
import DeskDay from "../components/DeskDay.svelte";

const state = vi.hoisted(() => ({
  settings: {} as Record<string, string>,
  blockerStats: vi.fn<typeof import("$shared/ipc/bindings").commands.blockerStats>(),
  timeCall: vi.fn<typeof import("$shared/ipc/bindings").commands.timeCall>(),
  taskCounts: vi.fn<typeof import("$domain/resources").taskCounts>(),
}));

vi.mock("$domain/preferences", () => ({
  preferences: {
    value: (key: string) => state.settings[key],
    enabled: (feature: string) => state.settings[`${feature}.enabled`] !== "false",
  },
}));
vi.mock("$domain/tabs", () => ({
  tabs: { profile: () => ({ id: "profile-a", name: "Alex Rivera" }) },
}));
vi.mock("$domain/resources", () => ({ taskCounts: state.taskCounts }));
vi.mock("$shared/ipc/bindings", async () => {
  const { mockBindings } = await import("$shared/testing/bindings");
  return mockBindings({
    blockerStats: state.blockerStats,
    timeCall: state.timeCall,
  });
});

beforeEach(() => {
  state.settings = {};
  state.blockerStats.mockReset().mockResolvedValue({
    status: "ok",
    data: { today: 42, last7Days: 42, days: [0, 0, 0, 0, 0, 0, 42] },
  });
  state.timeCall.mockReset().mockResolvedValue({
    kind: "focus_days",
    days: [{ day: 0, seconds: 120, sessions: 1, completed: 1 }],
  });
  state.taskCounts.mockReset().mockResolvedValue({
    inbox: 0,
    today: 3,
    overdue: 1,
    upcoming: 1,
    all: 4,
    completed: 0,
    trash: 0,
  });
});

afterEach(() => {
  cleanup();
  vi.useRealTimers();
});

const FIGURES = [
  ["Ads & trackers blocked", "blockerStats"],
  ["Focused", "timeCall"],
  ["Due today", "taskCounts"],
] as const;

test.each([
  ["ui.newtab-trackers", "Ads & trackers blocked"],
  ["ui.newtab-focus", "Focused"],
  ["time.enabled", "Focused"],
  ["tasks.enabled", "Due today"],
])("%s hides its desk figure and skips its read", async (setting, hidden) => {
  state.settings[setting] = "false";
  const screen = await render(DeskDay);
  for (const [label, read] of FIGURES) {
    const figure = screen.getByText(label, { exact: true });
    if (label === hidden) {
      await expect.element(figure).not.toBeInTheDocument();
      expect(state[read]).not.toHaveBeenCalled();
    } else {
      await expect.element(figure).toBeVisible();
      expect(state[read]).toHaveBeenCalledTimes(1);
    }
  }
});

test.each([false, true])(
  "the private desk skips the day and its reads, with work = %s",
  async (docked) => {
    const search = createRawSnippet(() => ({ render: () => '<input aria-label="Search" />' }));
    const screen = await render(Desk, { search, incognito: true, docked });
    await expect.element(screen.getByRole("textbox", { name: "Search" })).toBeInTheDocument();
    expect(screen.container.querySelector(".day, .figures")).toBeNull();
    for (const [label, read] of FIGURES) {
      await expect.element(screen.getByText(label, { exact: true })).not.toBeInTheDocument();
      expect(state[read]).not.toHaveBeenCalled();
    }
  },
);

test("a refused blocker read falls back to zero and leaves the other figures on the desk", async () => {
  state.blockerStats.mockResolvedValueOnce({ status: "error", error: null });
  const screen = await render(DeskDay);
  const figure = (label: string) =>
    [...screen.container.querySelectorAll(".figure")]
      .find((item) => item.querySelector(".name")?.textContent === label)
      ?.querySelector(".value")?.textContent;
  expect(state.blockerStats).toHaveBeenCalledWith("profile-a");
  expect(figure("Ads & trackers blocked")).toBe("0");
  await expect.poll(() => figure("Due today")).toBe("3");
  await expect.element(screen.getByRole("button", { name: /Focused/u })).toBeVisible();
});

test.each([undefined, "false"])("greeting stays hidden with preference %s", async (greeting) => {
  if (greeting !== undefined) state.settings["ui.newtab-greeting"] = greeting;
  const screen = await render(DeskDay);
  await expect.element(screen.getByRole("img", { name: "Zephium" })).toBeVisible();
  expect(screen.container.querySelector(".greeting")).toBeNull();
});

test("the enabled greeting stands above the wordmark and the figures", async () => {
  state.settings["ui.newtab-wordmark"] = "true";
  state.settings["ui.newtab-greeting"] = "true";
  state.settings["ui.newtab-name"] = "true";
  const screen = await render(DeskDay);
  await expect.element(screen.getByRole("img", { name: "Zephium" })).toBeVisible();
  const day = screen.container.querySelector(".day")!;
  const [greeting, wordmark, figures] = day.children;
  expect(wordmark?.getAttribute("aria-label")).toBe("Zephium");
  expect(greeting?.textContent).toMatch(/, Alex$/u);
  expect(figures?.classList).toContain("figures");
});

test("the wordmark preference hides the wordmark and keeps the figures", async () => {
  state.settings["ui.newtab-wordmark"] = "false";
  const screen = await render(DeskDay);
  await expect.element(screen.getByRole("img", { name: "Zephium" })).not.toBeInTheDocument();
  await expect.element(screen.getByText("Ads & trackers blocked")).toBeVisible();
});

test("an idle desk refreshes its greeting and figures on return without polling", async () => {
  vi.useFakeTimers({ toFake: ["Date", "setTimeout", "clearTimeout"] });
  const midnight = new Date(2026, 10, 24);
  vi.setSystemTime(midnight.getTime() - 1000);
  state.settings["ui.newtab-greeting"] = "true";
  state.settings["tasks.enabled"] = "false";
  state.settings["time.enabled"] = "false";
  const screen = await render(DeskDay);
  const greeting = () => screen.container.querySelector(".greeting")?.textContent;
  expect(greeting()).toBe("Good evening");
  expect(state.blockerStats).toHaveBeenCalledTimes(1);
  const pending = vi.getTimerCount();

  await vi.advanceTimersByTimeAsync(60_000);
  expect(state.blockerStats).toHaveBeenCalledTimes(1);
  window.dispatchEvent(new Event("focus"));
  flushSync();
  expect(greeting()).toBe("Working late");
  expect(state.blockerStats).toHaveBeenCalledTimes(2);
  expect(vi.getTimerCount()).toBe(pending);

  screen.unmount();
  window.dispatchEvent(new Event("focus"));
  await vi.advanceTimersByTimeAsync(60_000);
  expect(state.blockerStats).toHaveBeenCalledTimes(2);
});
