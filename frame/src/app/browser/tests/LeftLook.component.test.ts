import "$styles/global.css";
import { afterEach, beforeAll, expect, test, vi } from "vitest";
import { page, userEvent } from "vitest/browser";
import { desks } from "$domain/desks";
import { favicons } from "$domain/favicons";
import { keymap } from "$domain/keymap";
import { surface } from "$domain/surface";
import { tabs } from "$domain/tabs";
import { uiCommands } from "$domain/ui-commands";
import * as sidebar from "$session/sidebar-mode.svelte";
import * as tools from "$session/tools.svelte";
import { paint, session, settle, shots } from "./left-look";

const working = vi.hoisted(() => ({
  elsewhere: [] as { desk: string; name: string; working: number; waiting: number }[],
  requests: [] as { state: string }[],
  sessions: [] as unknown[],
}));
vi.mock("$domain/desk-agents", () => ({
  deskAgents: {
    previewing: false,
    available: true,
    get current() {
      return { elsewhere: working.elsewhere, requests: working.requests, driving: [] };
    },
    refresh: async () => {},
    follow: () => {},
    startNative: async () => {},
    stopNative: async () => {},
    connect: async () => {},
  },
}));
vi.mock("$domain/agent-sessions", async (original) => ({
  ...(await original<object>()),
  agentSessions: {
    scope: () => ({ profile: "profile-a", space: "space-a" }),
    bySpace: () => working.sessions,
    needs: () => [],
    install: () => () => {},
  },
}));
vi.mock("$shared/platform", () => ({ IS_MAC: true, IS_WINDOWS: false }));
vi.mock("$shared/ipc/bindings", async () => {
  const { mockBindings } = await import("$shared/testing/bindings");
  const { snapshot } = await import("$shared/testing/home-wire");
  const { accountFixture, usageFixture } = await import("$shared/testing/account");
  const account = accountFixture({
    signed_in: true,
    email: "ada@example.com",
    name: "Ada Lovelace",
    plan: "pro",
    usage: usageFixture({ used_percent: 34 }),
  });
  const ok = async () => ({ accepted: true, operation_id: null }) as never;
  return mockBindings({
    homeSnapshot: async () => snapshot([]) as never,
    timeCall: async () => ({ kind: "focus_days" as const, days: [] }),
    pagePermissionCardHost: async () => {},
    tabsBootstrap: async () => {},
    tabsActivate: ok,
    tabsOpen: ok,
    sidebarSetHidden: async () => {},
    sidebarPeek: async () => {},
    sidebarSetWidth: async () => {},
    sidebarResize: async () => false,
    sidebarResizeGuide: async () => true,
    settingGet: async (key: string) => (key === "notice.seen-version" ? "1.0.6" : null),
    aboutInfo: async () => ({ version: "1.1.0", os: "macOS 26.1.0", arch: "aarch64" }),
    updateStatus: async () => ({ state: "upToDate" }) as never,
    updateHighlights: async () => null,
    settingSet: ok,
    accountGet: async () => ({ account, fault: null, retry_after: null }),
    keymapEntries: async () => [
      {
        id: "launcher.toggle",
        title: "Toggle Launcher",
        group: "global" as const,
        accelerator: "CmdOrCtrl+Shift+Space",
        default_accelerator: "CmdOrCtrl+Shift+Space",
        customizable: true,
        customized: false,
      },
    ],
  });
});
vi.mock("$domain/inbox", () => ({
  InboxBadge: class {
    value = { needs_you: 2, results: 0, updates: 0, captures: 0 };
    start = async () => {};
    dispose() {}
  },
  InboxSession: class {
    items = [];
    start = async () => {};
    dispose() {}
  },
}));
vi.mock("$domain/tasks", async (original) => ({
  ...(await original<object>()),
  TodayCounts: class {
    value = { today: 3, overdue: 0 };
    start = async () => {};
    dispose() {}
  },
}));

beforeAll(async () => {
  await uiCommands.init();
  await keymap.init();
});
afterEach(() => {
  working.elsewhere = [];
  working.requests = [];
  working.sessions = [];
  tools.close();
  sidebar.setMode("default");
  desks.follow(null);
  desks.connect(null);
  favicons.dispose();
  surface.dispose();
  tabs.dispose();
  document.body.replaceChildren();
});

/** One desk waiting on the person and one coding session at work. */
function busy([, standing]: string[]) {
  working.elsewhere = [
    { desk: standing ?? "", name: "Standing desks under $400", working: 0, waiting: 1 },
  ];
  working.sessions = [session("s-1", "Fix the login redirect on Safari", 12)];
}

for (const theme of ["light", "dark"] as const)
  for (const [width, height] of [
    [1200, 800],
    [1600, 1000],
  ] as const)
    test(`the left side with a page in front, ${theme}, ${width}`, async () => {
      document.documentElement.dataset.theme = theme;
      await page.viewport(width, height);
      await paint({ active: "a1", desks: busy });
      await expect
        .element(
          page.getByRole("button", { name: /^Fix the login redirect on Safari, Working 12/ }),
        )
        .toBeVisible();
      const head = document.querySelector<HTMLElement>(".sidebar-head")!;
      const controls = [...head.querySelectorAll("button")].map((button) =>
        button.getAttribute("aria-label"),
      );
      expect(controls[0]).toBe("Spaces: Personal");
      expect(controls.at(-1)).toBe("Toggle sidebar");
      expect(document.querySelector(".space-bar[data-foot]")).toBeNull();
      expect(document.querySelector(".desk-name")).toBeNull();
      await settle();
      await page.screenshot({ path: `${shots}/page-${theme}-${width}.png` });
    });

for (const theme of ["light", "dark"] as const)
  test(`the left side with the desk in front, ${theme}`, async () => {
    document.documentElement.dataset.theme = theme;
    await page.viewport(1200, 800);
    await paint({ active: "home" });
    await expect.poll(() => document.querySelector(".search-row")).not.toBeNull();
    const search = page.getByRole("button", { name: "Search or enter an address" });
    await expect.element(search).toHaveAttribute("aria-keyshortcuts", "⇧⌘Space");
    await settle();
    await page.screenshot({ path: `${shots}/desk-${theme}.png` });
  });

for (const theme of ["light", "dark"] as const)
  test(`a tool in the sidebar's place and back, ${theme}`, async () => {
    document.documentElement.dataset.theme = theme;
    await page.viewport(1200, 800);
    const screen = await paint({ active: "a1" });
    await settle();
    await screen.getByRole("button", { name: /^Tasks(,|$)/ }).click();
    await expect.poll(() => document.querySelector(".tool-panel")).not.toBeNull();
    await settle();
    await page.screenshot({ path: `${shots}/tool-${theme}.png` });
    // The column holds back, the open pages and the kept apps; no other tool, no profile.
    expect(document.querySelector(".toolbar .tool-strip")).toBeNull();
    expect(document.querySelector(".toolbar .profile")).toBeNull();
    const rail = [...document.querySelectorAll<HTMLElement>(".toolbar [data-zephium-tab-id]")].map(
      (row) => row.dataset.zephiumTabId,
    );
    expect(rail.slice(0, 5)).toEqual(["home", "a1", "a2", "a4", "a3"]);
    expect(rail).toContain("s1");
    await screen.getByRole("button", { name: "Back", exact: true }).click();
    await expect.poll(() => document.querySelector(".tool-panel")).toBeNull();
    await expect.poll(() => document.querySelector(".toolbar .tool-strip")).not.toBeNull();
    await settle();
    await page.screenshot({ path: `${shots}/tool-back-${theme}.png` });

    await screen.getByRole("button", { name: /^Notes(,|$)/ }).click();
    await expect.poll(() => document.querySelector(".tool-panel")).not.toBeNull();
    await userEvent.keyboard("{Escape}");
    await expect.poll(() => document.querySelector(".tool-panel")).toBeNull();
    expect(document.querySelector(".toolbar .profile")).not.toBeNull();
  });

for (const theme of ["light", "dark"] as const)
  test(`the space switcher in the top row, ${theme}`, async () => {
    document.documentElement.dataset.theme = theme;
    await page.viewport(1200, 800);
    const screen = await paint({ active: "a1" });
    await settle();
    await screen.getByRole("button", { name: /^Spaces: Personal/ }).click();
    await settle();
    await page.screenshot({ path: `${shots}/spaces-${theme}.png` });
  });

for (const theme of ["light", "dark"] as const)
  test(`the profile menu beside its button, ${theme}`, async () => {
    document.documentElement.dataset.theme = theme;
    await page.viewport(1200, 800);
    const screen = await paint({ active: "a1" });
    await settle();
    const button = screen.getByRole("button", { name: /^Tools/ });
    await button.click();
    await settle();
    await page.screenshot({ path: `${shots}/profile-${theme}.png` });
    const stack = document.querySelector<HTMLElement>(".profile-stack")!;
    // Beside its button, never over the column of tools.
    expect(stack.getBoundingClientRect().left).toBeGreaterThan(
      button.element().getBoundingClientRect().right,
    );
    const first = stack.querySelector<HTMLElement>("[role=menuitem]");
    expect(first?.textContent).toContain("ada@example.com");
    for (const name of ["History", "Settings"])
      await expect
        .element(page.getByRole("menuitem", { name: new RegExp(`^${name}`) }))
        .toBeVisible();
    await userEvent.keyboard("{Escape}");
    await expect.element(button).toHaveAttribute("aria-expanded", "false");
  });

for (const theme of ["light", "dark"] as const)
  test(`icons only, ${theme}`, async () => {
    document.documentElement.dataset.theme = theme;
    await page.viewport(1200, 800);
    sidebar.setMode("compact");
    await paint({ active: "a1" });
    await settle();
    await page.screenshot({ path: `${shots}/icons-only-${theme}.png` });
  });
