import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { page, userEvent } from "vitest/browser";
import { render } from "vitest-browser-svelte";
import "$styles/global.css";
import type { InstalledAgentV1, OnboardingAfterV1 } from "$shared/ipc/bindings";
import { emitNativeEvent } from "$shared/testing/native-events";
import { browserImport, type ImportAdapter, type ImportJob } from "$domain/browser-import";
import { fakeTabs } from "./onboarding-tabs.svelte";
import OnboardingApp from "../OnboardingApp.svelte";

const native = vi.hoisted(() => ({
  agents: vi.fn<() => Promise<InstalledAgentV1[]>>(),
  finish: vi.fn<(_after: OnboardingAfterV1 | null) => Promise<boolean>>(),
  install: vi.fn(),
  status: vi.fn(),
  makeDefault: vi.fn(),
  blocking: vi.fn(),
  protection: true,
  revision: 0,
}));

const importSources: ImportAdapter["sources"] = async () => [
  {
    id: "chrome",
    browser: "chrome",
    name: "Chrome",
    profiles: [{ id: "Default", name: "Personal" }],
    kinds: ["bookmarks", "history"],
    needsPermission: false,
    running: false,
  },
];
let report: ((job: ImportJob) => void) | undefined;
const importer: ImportAdapter = {
  sources: importSources,
  start: async () => true,
  cancel: async () => {},
  openPermissionSettings: async () => {},
  onProgress(listener) {
    report = listener;
    return () => (report = undefined);
  },
};

vi.mock("$shared/ipc/bindings", async () => {
  const { mockBindings } = await import("$shared/testing/bindings");
  return mockBindings({
    settingGet: async (key) => (key === "ui.reduce-motion" ? "true" : null),
    uiInfo: async () => ({ material: "none" }),
    uiReady: async () => true,
    operationsReconcile: async () => [],
    onboardingFinish: native.finish,
    onboardingPlayIntro: async () => true,
    agentsInstalled: native.agents,
    controlCliInstall: native.install,
    keymapEntries: async () => [
      {
        id: "tab.new",
        title: "New Tab",
        group: "file",
        accelerator: "CmdOrCtrl+Y",
        default_accelerator: "CmdOrCtrl+T",
        customizable: true,
        customized: true,
      },
    ],
    launcherTrigger: async () => ({
      shortcut: "CmdOrCtrl+Shift+Space",
      default_shortcut: "CmdOrCtrl+Shift+Space",
      registered: true,
      editable: true,
      double_tap: "off",
      double_tap_supported: true,
      accessibility: true,
    }),
    tabsOpen: async () => {
      fakeTabs.open();
      return { accepted: true, operation_id: null };
    },
    defaultBrowserStatus: native.status,
    defaultBrowserRequest: native.makeDefault,
    blockerStatus: async () =>
      ({
        status: "ok",
        data: {
          projection_revision: String(++native.revision).padStart(32, "0"),
          protection: native.protection ? "active" : "disabled",
          desired_enabled: native.protection,
        },
      }) as Awaited<ReturnType<typeof import("$shared/ipc/bindings").commands.blockerStatus>>,
    blockerSetEnabled: native.blocking,
  });
});
vi.mock("$domain/tabs", async () => ({
  tabs: (await import("./onboarding-tabs.svelte")).fakeTabs,
}));

beforeEach(async () => {
  vi.resetAllMocks();
  native.agents.mockResolvedValue([]);
  native.finish.mockResolvedValue(true);
  native.status.mockResolvedValue({ is_default: false, can_request: true });
  native.protection = true;
  native.revision = 0;
  fakeTabs.reset();
  browserImport.provide(importer);
  await page.viewport(1320, 860);
});
afterEach(() => {
  browserImport.provide(null);
  delete document.documentElement.dataset.reduceMotion;
  delete document.documentElement.dataset.theme;
});

async function enter(title: string) {
  await userEvent.keyboard("{Enter}");
  await expect.element(page.getByRole("heading", { name: title })).toHaveFocus();
}

async function start() {
  const screen = await render(OnboardingApp);
  await expect.element(screen.getByRole("button", { name: /Get started/ })).toBeEnabled();
  await enter("Bring your browser with you.");
  return screen;
}

async function basics() {
  await enter("Keep what you use every day.");
  await enter("Yours from the first tab.");
}

async function agents() {
  native.agents.mockResolvedValue(["claude_code", "codex"]);
  const screen = await start();
  await basics();
  await enter("New tabs open your desk.");
  await enter("Your agents, on the desk.");
  return screen;
}

test("walks the no-agent path, keeps Essentials optional, focuses headings, and opens Today", async () => {
  const screen = await start();
  await expect.element(screen.getByRole("list", { name: "Step 1 of 4" })).toBeVisible();
  await enter("Keep what you use every day.");
  const slack = screen.getByRole("button", { name: "Keep Slack", exact: true });
  await slack.click();
  await expect
    .element(screen.getByRole("button", { name: "Remove Slack", exact: true }))
    .toHaveAttribute("aria-pressed", "true");
  const heading = screen.getByRole("heading", { name: "Keep what you use every day." });
  (heading.element() as HTMLElement).focus();
  await enter("Yours from the first tab.");
  await screen.getByRole("button", { name: "Back", exact: true }).click();
  await expect
    .element(screen.getByRole("heading", { name: "Bring your browser with you." }))
    .toHaveFocus();
  await basics();
  await enter("New tabs open your desk.");
  await enter("You're all set.");
  expect(screen.container.querySelector("canvas.air")).toBeNull();
  await expect.element(screen.getByText("Search from any app")).toBeVisible();
  await userEvent.keyboard("{Enter}");
  await expect.poll(() => native.finish.mock.calls).toEqual([[null]]);
});

test("leaves Import with null intent and retries a refused handover", async () => {
  native.finish.mockResolvedValueOnce(false);
  const screen = await start();
  fakeTabs.showPage("https://example.test/");
  await screen.getByRole("button", { name: "Skip setup" }).click();
  await expect.element(screen.getByText("The browser could not open. Try again.")).toBeVisible();
  expect(fakeTabs.opened()).toBe(1);
  await screen.getByRole("button", { name: "Skip setup" }).click();
  await expect.poll(() => native.finish.mock.calls).toEqual([[null], [null]]);
});

test("puts settled imported bookmarks in the window and Ready", async () => {
  const screen = await start();
  await screen.getByRole("radio", { name: "Chrome" }).click();
  await screen.getByRole("button", { name: "Import", exact: true }).click();
  report?.({
    source: "chrome",
    profile: "Default",
    finished: true,
    cancelled: false,
    kinds: [{ kind: "bookmarks", state: "done", done: 7, total: 7 }],
  });
  await expect
    .poll(() => screen.container.querySelector("[data-imported]")?.textContent)
    .toContain("From Chrome");
  (
    screen.getByRole("heading", { name: "Bring your browser with you." }).element() as HTMLElement
  ).focus();
  await basics();
  await enter("New tabs open your desk.");
  await enter("You're all set.");
  await expect.element(screen.getByText("7 bookmarks from Chrome")).toBeVisible();
});

test("stays on the first static beat with reduced motion and updates on chip selection", async () => {
  const screen = await start();
  await basics();
  await enter("New tabs open your desk.");
  const search = screen.getByRole("button", { name: "Search draws a map" });
  await expect.element(search).toHaveAttribute("aria-pressed", "true");
  const today = screen.getByRole("button", { name: "Today shows it all" });
  await today.click();
  await expect.element(today).toHaveAttribute("aria-pressed", "true");
  await expect.element(screen.getByText(/Open Zephium to see what's running/)).toBeVisible();
  expect(screen.getByRole("button", { name: "Play again" }).query()).toBeNull();
});

test("ignores an agent lookup that finishes after entering Desk", async () => {
  let complete!: (agents: InstalledAgentV1[]) => void;
  native.agents.mockImplementation(() => new Promise((resolve) => (complete = resolve)));
  const screen = await start();
  await basics();
  await enter("New tabs open your desk.");
  complete(["claude_code"]);
  await enter("You're all set.");
  expect(screen.getByText("Your agents, on the desk.").query()).toBeNull();
  expect(native.agents).toHaveBeenCalledOnce();
});

test("offers one agent handover and waits for the CLI installation to settle", async () => {
  let complete!: (result: unknown) => void;
  native.install.mockImplementation(() => new Promise((resolve) => (complete = resolve)));
  const screen = await agents();
  await expect.element(screen.getByRole("list", { name: "Step 4 of 5" })).toBeVisible();
  const startSession = screen.getByRole("button", { name: "Start a session" });
  await startSession.first().click();
  await expect
    .element(screen.getByRole("button", { name: "Starts after setup" }))
    .toHaveAttribute("aria-pressed", "true");
  expect(native.finish).not.toHaveBeenCalled();
  expect(native.install).not.toHaveBeenCalled();
  const installer = screen.getByRole("button", { name: "Install", exact: true });
  await installer.click();
  await expect.element(installer).toHaveAttribute("aria-busy", "true");
  expect(screen.getByText("Installed", { exact: true }).query()).toBeNull();
  complete({
    status: "ok",
    data: {
      installed: true,
      on_path: true,
      path: "/usr/local/bin/zephium",
      shell_setup: null,
    },
  });
  await expect.element(screen.getByText("Installed", { exact: true })).toBeVisible();
  (
    screen.getByRole("heading", { name: "Your agents, on the desk." }).element() as HTMLElement
  ).focus();
  await enter("You're all set.");
  await userEvent.keyboard("{Enter}");
  await expect
    .poll(() => native.finish.mock.calls)
    .toEqual([[{ kind: "start_agent", agent: "claude_code" }]]);
});

test("shows one shell line after retrying a busy installation", async () => {
  native.install.mockResolvedValueOnce({ status: "error", error: "busy" }).mockResolvedValueOnce({
    status: "ok",
    data: {
      installed: true,
      on_path: false,
      path: "/Users/person/.local/bin/zephium",
      shell_setup: {
        shell: "fish",
        zsh: "zsh export",
        bash: "bash export",
        fish: "fish_add_path $HOME/.local/bin",
      },
    },
  });
  const screen = await agents();
  const install = screen.getByRole("button", { name: "Install", exact: true });
  await install.click();
  await expect
    .element(screen.getByText("Couldn't install. Try again, or later in Settings."))
    .toBeVisible();
  await install.click();
  await expect.element(screen.getByText("fish_add_path $HOME/.local/bin")).toBeVisible();
  expect(screen.getByText("bash export").query()).toBeNull();
  expect(screen.getByText("zsh export").query()).toBeNull();
  const clipboard = vi.spyOn(navigator.clipboard, "writeText").mockResolvedValue();
  try {
    await screen.getByRole("button", { name: "Copy", exact: true }).click();
    expect(clipboard).toHaveBeenCalledWith("fish_add_path $HOME/.local/bin");
    await expect.element(screen.getByRole("button", { name: "Copied" })).toBeVisible();
  } finally {
    clipboard.mockRestore();
  }
});

test("does not offer Install again when native finds a conflict", async () => {
  native.install.mockResolvedValue({ status: "error", error: "conflict" });
  const screen = await agents();
  await screen.getByRole("button", { name: "Install", exact: true }).click();
  await expect
    .element(screen.getByText("Another zephium command is already there. Manage it in Settings."))
    .toBeVisible();
  expect(screen.getByRole("button", { name: "Install", exact: true }).query()).toBeNull();
});

test("Basics waits for default-browser and blocker confirmation", async () => {
  let finishDefault!: (status: unknown) => void;
  let finishBlocker!: (status: unknown) => void;
  native.makeDefault.mockImplementation(() => new Promise((resolve) => (finishDefault = resolve)));
  native.blocking.mockImplementation(() => new Promise((resolve) => (finishBlocker = resolve)));
  const screen = await start();
  await basics();
  const makeDefault = screen.getByRole("button", { name: "Make default" });
  await makeDefault.click();
  await expect.element(makeDefault).toBeDisabled();
  finishDefault({ is_default: true, can_request: true });
  await expect.element(screen.getByText("Zephium is your default browser")).toBeVisible();
  const protection = screen.getByRole("switch", { name: "Block ads and trackers" });
  await protection.click();
  expect(native.blocking).toHaveBeenCalledWith(false);
  await expect.element(protection).toHaveAttribute("aria-checked", "true");
  native.protection = false;
  finishBlocker({ accepted: false, operation_id: null });
  await expect.element(protection).toHaveAttribute("aria-checked", "false");
});

test("Basics explains when an installed app is needed", async () => {
  native.status.mockResolvedValue({ is_default: false, can_request: false });
  const screen = await start();
  await basics();
  await expect.element(screen.getByText("Available in the installed app")).toBeVisible();
  expect(screen.getByRole("button", { name: "Make default" }).query()).toBeNull();
  emitNativeEvent("uiCommand", "preference.ui.reduce-motion=true");
});
