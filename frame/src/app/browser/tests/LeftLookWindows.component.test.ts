import "$styles/global.css";
import { afterEach, beforeAll, expect, test, vi } from "vitest";
import { page } from "vitest/browser";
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
vi.mock("$shared/platform", () => ({ IS_MAC: false, IS_WINDOWS: true }));
vi.mock("@tauri-apps/api/window", () => ({
  getCurrentWindow: () => ({
    isMaximized: async () => false,
    onResized: async () => () => {},
    onFocusChanged: async () => () => {},
    minimize: async () => {},
    toggleMaximize: async () => {},
    close: async () => {},
  }),
}));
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
  test(`the left side on Windows, ${theme}`, async () => {
    document.documentElement.dataset.theme = theme;
    await page.viewport(1200, 800);
    const screen = await paint({ active: "a1", desks: busy });
    await settle();
    // Windows draws its caption buttons at the far corner; the row keeps none of the lights' room.
    expect(document.querySelector(".sidebar-head")?.hasAttribute("data-lights")).toBe(false);
    await page.screenshot({ path: `${shots}/windows-${theme}.png` });
    await screen.getByRole("button", { name: /^Tasks(,|$)/ }).click();
    await settle();
    await page.screenshot({ path: `${shots}/windows-tool-${theme}.png` });
  });
