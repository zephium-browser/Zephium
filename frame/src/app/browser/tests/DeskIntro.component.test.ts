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
import { deskIntro, updateNotices } from "$features/updates";
import Shell from "../Shell.svelte";

const native = vi.hoisted(() => ({
  notice: "pending",
  mode: "home",
  after: vi.fn<() => Promise<OnboardingAfterV1 | null>>(),
  open: vi.fn(),
  startAgent: vi.fn(),
}));

vi.mock("$domain/work-environment", async (original) => {
  const environment = await original<typeof import("$domain/work-environment")>();
  environment.stage.requestAgentStart = native.startAgent;
  return environment;
});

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
  };
  return {
    commands: new Proxy(overrides, {
      get: (target, key) =>
        typeof key === "string" ? (target[key] ?? (async () => null)) : undefined,
    }),
  };
});

function project(
  active: "desk" | "page",
  kind: "default" | "incognito" = "default",
  number = 100,
  selectedDesk?: string,
) {
  const tab = tabFixture({
    id: active,
    url: active === "desk" ? null : "https://example.test/",
    home: active === "desk",
    projection_revision: revision(number),
  });
  emitNativeEvent("itemsChanged", {
    projection_revision: revision(number),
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
  native.open.mockImplementation(async () => {
    project("desk", "default", 101);
    return { accepted: true, operation_id: null };
  });
  await page.viewport(1250, 850);
  await Promise.all([preferences.init(), surface.init(), tabs.init()]);
});
afterEach(() => {
  updateNotices.dispose();
  preferences.dispose();
  surface.dispose();
  tabs.dispose();
  vi.resetAllMocks();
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
  await expect.element(screen.getByRole("region", { name: "What's new in Zephium" })).toBeVisible();
  expect(native.open).toHaveBeenCalledOnce();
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
  native.notice = "done";
  native.after.mockResolvedValue({ kind: "start_agent", agent: "codex" });
  project("desk", "default", 100, "desk-1");
  await updateNotices.init();
  await render(Shell);
  await expect.poll(() => native.startAgent.mock.calls).toEqual([["codex"]]);
  expect(native.after).toHaveBeenCalledOnce();
});
