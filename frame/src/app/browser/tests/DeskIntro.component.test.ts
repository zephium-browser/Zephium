import "$styles/global.css";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { page } from "vitest/browser";
import { render } from "vitest-browser-svelte";
import type { ItemsState, OnboardingAfterV1 } from "$shared/ipc/bindings";
import { revision, spaceFixture, tabFixture } from "$shared/testing/fixtures";
import { emitNativeEvent } from "$shared/testing/native-events";
import { preferences } from "$domain/preferences";
import { surface } from "$domain/surface";
import { tabs } from "$domain/tabs";
import { stage } from "$domain/work-environment";
import { deskIntro, updateNotices } from "$features/updates";
import Shell from "../Shell.svelte";

const native = vi.hoisted(() => ({
  notice: "pending",
  mode: "home",
  after: vi.fn<() => Promise<OnboardingAfterV1 | null>>(),
  open: vi.fn(),
}));

vi.mock("$shared/ipc/bindings", () => {
  const overrides: Record<string, unknown> = {
    aboutInfo: async () => ({ version: "1.0.1", os: "macOS", arch: "arm64" }),
    settingGet: async (name: string) =>
      ({
        "notice.desk-intro": native.notice,
        "notice.seen-version": "1.0.0",
        "home.mode": native.mode,
      })[name] ?? null,
    settingSet: async () => ({ accepted: true, operation_id: null }),
    searchShortcutDefaults: async () => [],
    agentsInstalled: async () => [],
    onboardingAfterTake: native.after,
    tabsOpen: native.open,
    deskCall: async () => ({ kind: "listed", desks: [], next: null, held: 0, selected: null }),
    homeSnapshot: async () => ({ profile: "p", space: "s", searches: [] }),
    timeCall: async () => ({ kind: "focus_days", days: [] }),
    controlNeeds: async () => ({ status: "ok", data: { confirms: [], pairs: [] } }),
  };
  return {
    commands: new Proxy(overrides, {
      get: (target, key) =>
        typeof key === "string" ? (target[key] ?? (async () => null)) : undefined,
    }),
  };
});

let projection = 0;
function project(
  active: "desk" | "page",
  kind: "default" | "incognito" = "default",
  selectedDesk?: string,
) {
  const current = revision(++projection);
  const tab = tabFixture({
    id: active,
    url: active === "desk" ? null : "https://example.test/",
    home: active === "desk",
    projection_revision: current,
  });
  emitNativeEvent("itemsChanged", {
    projection_revision: current,
    profile: { id: "p", name: "Personal", kind },
    spaces: [spaceFixture("s", "Personal")],
    active_space_id: "s",
    nodes: [
      { id: tab.id, parent_id: null, section: "today", kind: { type: "tab", tab_id: tab.id } },
    ],
    tabs: [tab],
    active: tab.id,
    split_group: null,
    home: native.mode === "home",
    selected_desk_id: selectedDesk,
  } satisfies ItemsState);
}

beforeEach(async () => {
  native.notice = "pending";
  native.mode = "home";
  native.after.mockResolvedValue(null);
  native.open.mockResolvedValue({ accepted: true, operation_id: null });
  await page.viewport(1250, 850);
  await Promise.all([preferences.init(), surface.init(), tabs.init()]);
});
afterEach(() => {
  updateNotices.dispose();
  preferences.dispose();
  surface.dispose();
  tabs.dispose();
  vi.resetAllMocks();
  vi.restoreAllMocks();
});

test("draws the intro in the Today slot while the field and sidebar stay live", async () => {
  project("desk");
  await updateNotices.init();
  const screen = await render(Shell);
  await expect.element(screen.getByRole("region", { name: "What's new in Zephium" })).toBeVisible();
  await expect.element(screen.getByRole("button", { name: "Today", exact: true })).toBeEnabled();
  expect(screen.container.querySelector("[data-today-overview]")).toBeNull();
  expect(screen.getByText("Zephium has a desk now").query()).toBeNull();
});

test("offers a restored page the desk card and opens the intro in a new tab", async () => {
  project("page");
  await updateNotices.init();
  const screen = await render(Shell);
  await expect.element(screen.getByText("Zephium has a desk now")).toBeVisible();
  expect(screen.getByRole("region", { name: "What's new in Zephium" }).query()).toBeNull();
  await screen.getByRole("button", { name: "Show me" }).click();
  await expect.poll(() => native.open.mock.calls).toEqual([[]]);
  expect(screen.getByRole("region", { name: "What's new in Zephium" }).query()).toBeNull();
  project("desk");
  await expect.element(screen.getByRole("region", { name: "What's new in Zephium" })).toBeVisible();
});

test.each(["desk", "page"] as const)(
  "leaves a private %s free of intro and card",
  async (active) => {
    project(active, "incognito");
    await updateNotices.init();
    const screen = await render(Shell);
    expect(screen.getByRole("region", { name: "What's new in Zephium" }).query()).toBeNull();
    expect(screen.getByText("Zephium has a desk now").query()).toBeNull();
  },
);

test("a previous acknowledgment leaves Today in place", async () => {
  native.notice = "done";
  project("desk");
  await updateNotices.init();
  const screen = await render(Shell);
  await expect.element(screen.getByRole("region", { name: "Desk", exact: true })).toBeVisible();
  expect(deskIntro.due()).toBe(false);
  expect(screen.getByRole("region", { name: "What's new in Zephium" }).query()).toBeNull();
  expect(screen.getByText("Zephium has a desk now").query()).toBeNull();
});

test("hands a native onboarding choice to the stage once when Today mounts", async () => {
  const start = vi.spyOn(stage, "requestAgentStart").mockImplementation(() => {});
  native.notice = "done";
  native.after.mockResolvedValue({ kind: "start_agent", agent: "codex" });
  project("page", "default", "desk-1");
  await updateNotices.init();
  const screen = await render(Shell);
  const today = screen
    .getByRole("region", { name: "Desk", exact: true })
    .getByRole("img", { name: "Zephium", exact: true });
  expect(native.after).not.toHaveBeenCalled();
  project("desk", "default", "desk-1");
  await expect.element(today).toBeVisible();
  await expect.poll(() => start.mock.calls).toEqual([["codex"]]);
  project("page", "default", "desk-1");
  await expect.element(today).not.toBeInTheDocument();
  project("desk", "default", "desk-1");
  await expect.element(today).toBeVisible();
  expect(start).toHaveBeenCalledExactlyOnceWith("codex");
  expect(native.after).toHaveBeenCalledOnce();
});
