import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { page } from "vitest/browser";
import { render } from "vitest-browser-svelte";
import "$styles/global.css";
import * as notices from "$session/notice.svelte";
import * as tools from "$session/tools.svelte";
import { preferences } from "$domain/preferences";
import { emitNativeEvent } from "$shared/testing/native-events";
import { accountFixture, usageFixture } from "$shared/testing/account";
import type { AccountReplyV1, AccountV1, ProfilesView } from "$shared/ipc/bindings";
import ToolShelf from "../components/ToolShelf.svelte";

const native = vi.hoisted(() => ({
  run: vi.fn(async () => ({ accepted: true, operation_id: null })),
  toolsMenu: vi.fn(async () => true),
  profiles: vi.fn(async () => ({ status: "ok" as const, data: null as ProfilesView | null })),
  switchTo: vi.fn(async () => ({ accepted: true, operation_id: null })),
  account: vi.fn(),
}));

const reply = (account: AccountV1): AccountReplyV1 => ({ account, fault: null, retry_after: null });

const names = (root: HTMLElement) =>
  [...root.querySelectorAll(".shelf-item")].map((item) =>
    item.querySelector(":scope > span:not(.ui-menu-icon, .shelf-keys)")?.textContent?.trim(),
  );

const avatar = { style: "initials" as const, color: 1, symbol: 0, revision: 0 };
const ROSTER: ProfilesView = {
  current: "p1",
  private: false,
  profiles: [
    { id: "p1", name: "Personal", kind: "default", avatar },
    { id: "p2", name: "Work", kind: "named", avatar: { ...avatar, color: 4 } },
  ],
};

vi.mock("$shared/ipc/bindings", async () => {
  const { mockBindings } = await import("$shared/testing/bindings");
  return mockBindings({
    runCommand: native.run,
    toolsMenuPopup: native.toolsMenu,
    profilesGet: native.profiles,
    profilesSwitch: native.switchTo,
    accountGet: native.account,
    settingGet: async () => null,
    sidebarSetHidden: async () => {},
    sidebarPeek: async () => {},
    sidebarSetWidth: vi.fn(async () => undefined),
  });
});

beforeEach(() => {
  native.account.mockReset().mockResolvedValue(reply(accountFixture()));
});

afterEach(() => tools.close());

const RULES = 3;

test("the stack stays out of reach until you are pressed", async () => {
  const screen = await render(ToolShelf);
  // The stack grows upward out of the case, so it needs room above it.
  screen.container.style.paddingBlockStart = "420px";
  const stack = screen.container.querySelector<HTMLElement>(".shelf-stack")!;
  const you = screen.getByRole("button", { name: "Tools", exact: true });

  // Inert, so the stack is neither clickable nor tabbable while concealed,
  // and hovering the case is not a request for it.
  expect(stack.inert).toBe(true);
  await you.hover();
  expect(stack.inert).toBe(true);

  await you.click();
  await expect.poll(() => stack.inert).toBe(false);
  await expect.element(you).toHaveAttribute("aria-expanded", "true");

  // Picking one puts the stack away; the panel it opened is the answer now.
  await screen.getByRole("menuitem", { name: "History", exact: true }).click();
  await expect.poll(() => stack.inert).toBe(true);
  expect(tools.activeTool()).toBe("history");
  await expect.poll(() => screen.container.querySelector(".case-lit")).not.toBeNull();

  await you.click();
  await expect.poll(() => stack.inert).toBe(false);
  const history = screen.getByRole("menuitem", { name: "History", exact: true });
  await expect.element(history).toHaveAttribute("aria-current", "true");
  // Its own row closes it again.
  await history.click();
  expect(tools.activeTool()).toBeNull();
});

test("reduced motion removes the closed stack's visibility delay", async () => {
  const previous = document.documentElement.dataset.reduceMotion;
  const screen = await render(ToolShelf);
  screen.container.style.paddingBlockStart = "420px";
  const stack = screen.container.querySelector<HTMLElement>(".shelf-stack")!;
  const delays = () =>
    getComputedStyle(stack)
      .transitionDelay.split(",")
      .map((value) => value.trim());
  try {
    delete document.documentElement.dataset.reduceMotion;
    if (matchMedia("(prefers-reduced-motion: reduce)").matches)
      expect(delays().every((delay) => delay === "0s")).toBe(true);
    else expect(delays().some((delay) => Number.parseFloat(delay) > 0)).toBe(true);
    const trigger = screen.getByRole("button", { name: /^Tools/ });
    await trigger.click();
    await expect.poll(() => stack.inert).toBe(false);
    document.documentElement.dataset.reduceMotion = "true";
    await trigger.click();
    await expect.poll(() => stack.inert).toBe(true);
    expect(delays().every((delay) => delay === "0s")).toBe(true);
  } finally {
    if (previous === undefined) delete document.documentElement.dataset.reduceMotion;
    else document.documentElement.dataset.reduceMotion = previous;
  }
});

test("the menu opens on who you are, your other profiles, your account, then what the strip does not hold", async () => {
  native.profiles.mockResolvedValueOnce({ status: "ok" as const, data: ROSTER });
  native.account.mockResolvedValue(
    reply(
      accountFixture({
        signed_in: true,
        email: "ada@example.com",
        name: "Ada Lovelace",
        plan: "pro",
        usage: usageFixture({ credit_units: null }),
      }),
    ),
  );
  await page.viewport(1200, 800);
  const screen = await render(ToolShelf);
  screen.container.style.paddingBlockStart = "520px";
  const you = screen.getByRole("button", { name: /^Tools/ });
  await expect.element(you).toHaveAttribute("aria-haspopup", "menu");
  await expect
    .poll(() => screen.container.querySelector(".shelf-me-name")?.textContent)
    .toBe("Personal");
  // Tasks, Notes, Time and Downloads live on the strip beside the case.
  expect(names(screen.container)).toEqual([
    "Voice",
    "Zephium Cloud",
    "AI Chat",
    "History",
    "Bookmarks",
    "Settings",
  ]);
  expect(screen.container.querySelectorAll(".shelf-rule")).toHaveLength(RULES);
  await you.click();
  const card = screen.getByRole("menuitem", { name: "Account — Ada, Pro" });
  await expect.element(card).toBeVisible();
  await expect.element(card).toHaveTextContent("42% used");
  // Nearest the case settles first, so each row's step counts from the foot.
  const steps = [
    ...screen.container.querySelectorAll<HTMLElement>(
      ".shelf-head, .shelf-chips, .shelf-account, .shelf-item",
    ),
  ].map((item) => Number(item.style.getPropertyValue("--step")));
  expect(steps).toEqual([8, 7, 6, 5, 4, 3, 2, 1, 0]);

  await screen.getByRole("menuitem", { name: "Switch to Work" }).click();
  expect(native.switchTo).toHaveBeenCalledWith("p2");
  await you.click();
  await screen.getByRole("menuitem", { name: "Private window" }).click();
  expect(native.run).toHaveBeenLastCalledWith("window.newPrivate");
  await you.click();
  await screen.getByRole("menuitem", { name: "Personal — Profile Settings" }).click();
  expect(native.run).toHaveBeenLastCalledWith("settings.profiles");
  await you.click();
  await card.click();
  expect(tools.activeTool()).toBe("account");
  await you.click();
  await screen.getByRole("menuitem", { name: /^Voice/ }).click();
  expect(native.run).toHaveBeenLastCalledWith("settings.voice");
  await you.click();
  await screen.getByRole("menuitem", { name: "Zephium Cloud", exact: true }).click();
  expect(native.run).toHaveBeenLastCalledWith("settings.cloud");
  await you.click();
  await screen.getByRole("menuitem", { name: "Settings", exact: true }).click();
  expect(native.run).toHaveBeenLastCalledWith("browser.settings");

  await you.click({ button: "right" });
  expect(native.toolsMenu).toHaveBeenCalledOnce();
});

test("signed out, the account row is the way in", async () => {
  const screen = await render(ToolShelf);
  screen.container.style.paddingBlockStart = "520px";
  await screen.getByRole("button", { name: /^Tools/ }).click();
  const card = screen.getByRole("menuitem", { name: "Sign in to Zephium" });
  await expect.element(card).toHaveTextContent("Cloud, voice and a shared usage pool");
  await card.click();
  expect(tools.activeTool()).toBe("account");
});

test("with the account service away, the menu carries no account row", async () => {
  native.account.mockResolvedValue(reply(accountFixture({ available: false })));
  const screen = await render(ToolShelf);
  await expect.poll(() => native.account.mock.calls.length).toBeGreaterThan(0);
  await new Promise((resolve) => setTimeout(resolve, 50));
  expect(screen.container.querySelector(".shelf-account")).toBeNull();
});

test("a private window is Private alone: no profiles, no account", async () => {
  native.profiles.mockResolvedValueOnce({
    status: "ok" as const,
    data: { ...ROSTER, private: true },
  });
  const screen = await render(ToolShelf);
  await expect
    .poll(() => screen.container.querySelector(".shelf-me-name")?.textContent)
    .toBe("Private");
  expect(screen.container.querySelector(".shelf-chips")).toBeNull();
  expect(screen.container.querySelector(".shelf-account")).toBeNull();
  expect(screen.container.querySelector(".shelf-private")).toBeNull();
});

test("with one profile the head is you alone, and a private window beside you", async () => {
  native.profiles.mockResolvedValueOnce({
    status: "ok" as const,
    data: { ...ROSTER, profiles: ROSTER.profiles.slice(0, 1) },
  });
  const screen = await render(ToolShelf);
  await expect
    .poll(() => screen.container.querySelector(".shelf-me-name")?.textContent)
    .toBe("Personal");
  expect(screen.container.querySelector(".shelf-chips")).toBeNull();
  expect(screen.container.querySelector(".shelf-private")?.getAttribute("aria-label")).toBe(
    "Private window",
  );
});

test("the private button becomes the way back while the private window is set aside", async () => {
  native.profiles.mockResolvedValueOnce({
    status: "ok" as const,
    data: { ...ROSTER, private_tabs: 2 },
  });
  const screen = await render(ToolShelf);
  screen.container.style.paddingBlockStart = "520px";
  await expect
    .poll(() => screen.container.querySelector(".shelf-private")?.getAttribute("aria-label"))
    .toBe("Back to private window");
  await screen.getByRole("button", { name: /^Tools/ }).click();
  const back = screen.getByRole("menuitem", { name: "Back to private window" });
  await expect.element(back).toHaveAttribute("data-aside", "true");
  await back.click();
  expect(native.run).toHaveBeenLastCalledWith("window.newPrivate");
});

test("a letter moves to the next row it starts", async () => {
  const screen = await render(ToolShelf);
  screen.container.style.paddingBlockStart = "520px";
  await screen.getByRole("button", { name: /^Tools/ }).click();
  const history = screen.getByRole("menuitem", { name: "History", exact: true });
  await expect.element(history).toBeVisible();
  (history.element() as HTMLElement).focus();
  (history.element() as HTMLElement).dispatchEvent(
    new KeyboardEvent("keydown", { key: "b", bubbles: true }),
  );
  await expect.element(screen.getByRole("menuitem", { name: "Bookmarks" })).toHaveFocus();
});

test("a feature switched off takes its row out, and an emptied group its rule", async () => {
  await preferences.init();
  const screen = await render(ToolShelf, { compact: true });
  emitNativeEvent("uiCommand", "preference.time.enabled=false");
  emitNativeEvent("uiCommand", "preference.ai.enabled=false");
  await expect
    .poll(() => names(screen.container))
    .toEqual([
      "Voice",
      "Zephium Cloud",
      "Tasks",
      "Notes",
      "History",
      "Downloads",
      "Bookmarks",
      "Settings",
    ]);
  for (const feature of ["notes", "tasks"])
    emitNativeEvent("uiCommand", `preference.${feature}.enabled=false`);
  await expect
    .poll(() => names(screen.container))
    .toEqual(["Voice", "Zephium Cloud", "History", "Downloads", "Bookmarks", "Settings"]);
  expect(screen.container.querySelectorAll(".shelf-rule")).toHaveLength(RULES);
  for (const feature of ["notes", "tasks", "time", "ai"])
    emitNativeEvent("uiCommand", `preference.${feature}.enabled=true`);
  preferences.dispose();
});

test("at rail width, each of the things you make opens in the panel from its row", async () => {
  const screen = await render(ToolShelf, { compact: true });
  screen.container.style.paddingBlockStart = "520px";
  const you = screen.getByRole("button", { name: /^Tools/ });
  for (const [label, kind] of [
    ["Tasks", "tasks"],
    ["Notes", "notes"],
    ["AI Chat", "ai"],
    ["Time & Focus", "time"],
  ] as const) {
    await you.click();
    await screen.getByRole("menuitem", { name: new RegExp(`^${label}`, "u") }).click();
    expect(tools.activeTool()).toBe(kind);
  }
});

test("a private window offers no AI Chat", async () => {
  native.profiles.mockResolvedValueOnce({
    status: "ok" as const,
    data: { ...ROSTER, private: true },
  });
  const screen = await render(ToolShelf, { compact: true });
  await expect
    .poll(() => screen.container.querySelector(".shelf-me-name")?.textContent)
    .toBe("Private");
  expect(names(screen.container)).not.toContain("AI Chat");
  expect(names(screen.container)).not.toContain("Voice");
  expect(names(screen.container)).toContain("Tasks");
});

test("at rail width a notice is its glyph on the case, and then it goes", async () => {
  const screen = await render(ToolShelf, { compact: true });
  screen.container.style.cssText = "padding:24px;inline-size:96px;background:var(--color-chrome)";
  expect(screen.container.querySelector(".pip")).toBeNull();

  notices.show("Link copied");
  await expect.element(screen.getByRole("status")).toHaveTextContent("Link copied");

  notices.show("Download started", "download");
  await expect.element(screen.getByRole("status")).toHaveTextContent("Download started");
  await expect.poll(() => screen.container.querySelector(".pip"), { timeout: 4000 }).toBeNull();
});

test("expanded, the case carries no glyph; the sidebar's own notice speaks", async () => {
  const screen = await render(ToolShelf);
  notices.show("Link copied");
  await new Promise((resolve) => setTimeout(resolve, 50));
  expect(screen.container.querySelector(".pip")).toBeNull();
});

test("a press on the page, which takes focus away, puts the stack away", async () => {
  const screen = await render(ToolShelf);
  screen.container.style.paddingBlockStart = "420px";
  const stack = screen.container.querySelector<HTMLElement>(".shelf-stack")!;
  await screen.getByRole("button", { name: /^Tools/ }).click();
  await expect.poll(() => stack.inert).toBe(false);
  window.dispatchEvent(new FocusEvent("blur"));
  await expect.poll(() => stack.inert).toBe(true);
});
