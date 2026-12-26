import "$styles/global.css";
import { createRawSnippet, tick } from "svelte";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { render } from "vitest-browser-svelte";
import { preferences } from "$domain/preferences";
import { tabs } from "$domain/tabs";
import { accountFixture } from "$shared/testing/account";
import { revision, spaceFixture, tabFixture } from "$shared/testing/fixtures";
import { emitNativeEvent } from "$shared/testing/native-events";
import NewTab from "../components/NewTab.svelte";

const host = vi.hoisted(() => ({ stats: vi.fn(), focus: vi.fn(), tasks: vi.fn() }));
vi.mock("$shared/ipc/bindings", async () => {
  const { mockBindings } = await import("$shared/testing/bindings");
  return mockBindings({
    tabsBootstrap: async () => {},
    captionReplay: async () => {},
    settingGet: async () => null,
    searchShortcutDefaults: async () => [],
    accountGet: async () => ({ account: accountFixture(), fault: null, retry_after: null }),
    blockerStats: host.stats,
    timeCall: host.focus,
    resourceCall: host.tasks,
  });
});

const personal = "00000000000000000000000501";
const other = "00000000000000000000000502";
let version = 0;

function show(id: string, kind: "default" | "named" | "incognito" = "default") {
  const projection_revision = revision(++version);
  const tab = tabFixture({ url: null, title: "", projection_revision });
  emitNativeEvent("itemsChanged", {
    projection_revision,
    profile: { id, name: "Alex", kind },
    spaces: [spaceFixture("space", "Main")],
    active_space_id: "space",
    tabs: [tab],
    active: tab.id,
    nodes: [],
    split_group: null,
  });
}

function overview(today: number, overdue: number) {
  return {
    profile: personal,
    response: {
      kind: "task_overview",
      lists: [],
      counts: { inbox: 0, today, overdue, upcoming: 0, all: today, completed: 0, trash: 0 },
    },
  };
}

beforeEach(async () => {
  vi.useFakeTimers({ toFake: ["Date"] });
  vi.setSystemTime(new Date(2026, 8, 28, 14, 32));
  host.stats
    .mockReset()
    .mockResolvedValue({ status: "ok", data: { today: 731, last7Days: 900, days: [] } });
  host.focus.mockReset().mockResolvedValue({
    kind: "focus_days",
    days: [{ day: 0, seconds: 17 * 60, sessions: 1, completed: 0 }],
  });
  host.tasks.mockReset().mockResolvedValue(overview(6, 3));
  await preferences.init();
  await tabs.init();
  show(personal);
});
afterEach(() => {
  tabs.dispose();
  preferences.dispose();
  vi.useRealTimers();
});

async function open() {
  const screen = await render(NewTab, {
    search: createRawSnippet(() => ({ render: () => "<span></span>" })),
  });
  screen.container.style.cssText = "width:1100px;height:760px";
  return screen;
}

test.each(["profile", "date"])(
  "changing the %s clears all three figures even if the new reads fail",
  async (change) => {
    const screen = await open();
    await expect.element(screen.getByText("731")).toBeInTheDocument();
    await expect.element(screen.getByRole("meter")).toHaveAttribute("aria-valuenow", "17");
    await expect
      .element(screen.getByRole("button", { name: /Due today 6 3 overdue/u }))
      .toBeInTheDocument();

    host.stats.mockRejectedValue(new Error("unavailable"));
    host.focus.mockResolvedValue({ kind: "error", error: "unavailable" });
    host.tasks.mockRejectedValue(new Error("unavailable"));
    if (change === "profile") show(other, "named");
    else {
      vi.setSystemTime(new Date(2026, 8, 29, 0, 1));
      document.dispatchEvent(new Event("visibilitychange"));
    }
    await expect.poll(() => host.tasks.mock.calls.length).toBe(2);
    expect(host.tasks).toHaveBeenLastCalledWith(change === "profile" ? other : personal, {
      kind: "task_overview",
      today: change === "profile" ? "2026-09-28" : "2026-09-29",
    });
    expect(screen.getByText("731").query()).toBeNull();
    expect(screen.getByText("17m").query()).toBeNull();
    expect(screen.getByRole("meter").query()).toBeNull();
    await expect
      .element(screen.getByRole("button", { name: /Due today/u }))
      .not.toHaveTextContent(/6|overdue/iu);
  },
);

test("refreshing the same day keeps the last figures until a new reading is available", async () => {
  const screen = await open();
  await expect.element(screen.getByText("731")).toBeInTheDocument();
  await expect.element(screen.getByRole("meter")).toHaveAttribute("aria-valuenow", "17");
  const count = screen.getByRole("button", { name: /Due today 6 3 overdue/u });
  await expect.element(count).toBeInTheDocument();

  host.stats.mockClear().mockRejectedValue(new Error("unavailable"));
  host.focus.mockClear().mockResolvedValue({ kind: "error", error: "unavailable" });
  vi.setSystemTime(new Date(2026, 8, 28, 14, 33));
  document.dispatchEvent(new Event("visibilitychange"));
  await tick();
  expect(host.stats).toHaveBeenCalledWith(personal);
  expect(host.focus).toHaveBeenCalledOnce();
  expect(host.tasks).toHaveBeenCalledOnce();
  expect(screen.getByText("731").query()).not.toBeNull();
  expect(screen.getByRole("meter").element().getAttribute("aria-valuenow")).toBe("17");
  expect(count.query()).not.toBeNull();
});

test("a late task overview cannot overwrite a newer count", async () => {
  let answer!: (result: ReturnType<typeof overview>) => void;
  host.tasks
    .mockReturnValueOnce(new Promise((resolve) => (answer = resolve)))
    .mockResolvedValue(overview(0, 0));
  const screen = await open();
  await expect.poll(() => host.tasks.mock.calls.length).toBe(1);
  emitNativeEvent("resourceChanged", {
    profile: personal,
    kind: "task",
    id: "task",
    revision: "2",
  });
  const empty = screen.getByRole("button", { name: /Due today 0 Nothing overdue/u });
  await expect.element(empty).toBeInTheDocument();
  answer(overview(6, 3));
  await new Promise(requestAnimationFrame);
  expect(empty.query()).not.toBeNull();
});

test("a private tab does not request or show figures", async () => {
  show(other, "incognito");
  const screen = await open();
  await tick();
  expect(screen.getByRole("meter").query()).toBeNull();
  expect(screen.getByRole("button", { name: /Due today/u }).query()).toBeNull();
  expect(host.stats).not.toHaveBeenCalled();
  expect(host.focus).not.toHaveBeenCalled();
  expect(host.tasks).not.toHaveBeenCalled();
});
