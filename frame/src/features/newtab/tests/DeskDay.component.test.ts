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
  const { accountFixture } = await import("$shared/testing/account");
  return mockBindings({
    accountGet: async () => ({ account: accountFixture(), fault: null, retry_after: null }),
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
  const screen = await render(DeskDay, { open: true });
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
    expect(screen.container.querySelector(".day, .line")).toBeNull();
    for (const [label, read] of FIGURES) {
      await expect.element(screen.getByText(label, { exact: true })).not.toBeInTheDocument();
      expect(state[read]).not.toHaveBeenCalled();
    }
  },
);

test("a refused blocker read falls back to zero and leaves the other figures on the desk", async () => {
  state.blockerStats.mockResolvedValueOnce({ status: "error", error: null });
  const screen = await render(DeskDay, { open: true });
  const figure = (label: string) =>
    [...screen.container.querySelectorAll(".figure")]
      .find((item) => item.querySelector(".name")?.textContent === label)
      ?.querySelector(".value")?.textContent;
  expect(state.blockerStats).toHaveBeenCalledWith("profile-a");
  expect(figure("Ads & trackers blocked")).toBe("0");
  await expect.poll(() => figure("Due today")).toBe("3");
  await expect.element(screen.getByRole("button", { name: /Focused/u })).toBeVisible();
});

test("the minute tick refreshes the day and is cancelled on unmount", async () => {
  vi.useFakeTimers({ toFake: ["Date", "setTimeout", "clearTimeout"] });
  const midnight = new Date(2026, 10, 24);
  vi.setSystemTime(midnight.getTime() - 1000);
  state.settings["tasks.enabled"] = "false";
  state.settings["time.enabled"] = "false";
  const screen = await render(DeskDay, { open: true });
  const date = () => screen.container.querySelector(".date")?.textContent;
  const before = date();
  expect(before).toBeTruthy();
  expect(state.blockerStats).toHaveBeenCalledTimes(1);
  const pending = vi.getTimerCount();

  await vi.advanceTimersByTimeAsync(1000);
  flushSync();
  expect(date()).toBe(
    new Intl.DateTimeFormat(undefined, {
      weekday: "long",
      month: "long",
      day: "numeric",
    }).format(midnight),
  );
  expect(date()).not.toBe(before);
  expect(state.blockerStats).toHaveBeenCalledTimes(2);
  expect(vi.getTimerCount()).toBe(pending);

  screen.unmount();
  expect(vi.getTimerCount()).toBe(pending - 1);
  await vi.advanceTimersByTimeAsync(60_000);
  expect(state.blockerStats).toHaveBeenCalledTimes(2);
});
