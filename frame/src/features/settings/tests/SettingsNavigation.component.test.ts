import { expect, test, vi } from "vitest";
import { page } from "vitest/browser";
import { render } from "vitest-browser-svelte";
import { flushSync } from "svelte";
import * as settings from "../lib/settings-state.svelte";
import "$styles/global.css";
import SettingsNavigation from "../components/SettingsNavigation.svelte";
import { loadIdentity, loadSectionIcons } from "../components/navigation-views";
import { commands } from "$shared/ipc/bindings";

vi.mock("../components/navigation-views", async (original) => {
  const views = await original<typeof import("../components/navigation-views")>();
  return {
    loadIdentity: vi.fn(views.loadIdentity),
    loadSectionIcons: vi.fn(views.loadSectionIcons),
  };
});

const catalog = vi.hoisted(() => ({ loaded: false }));
vi.mock("../lib/catalog", async (original) => {
  catalog.loaded = true;
  return original<typeof import("../lib/catalog")>();
});

const native = vi.hoisted(() => ({
  available: true,
  runCommand: vi.fn(async () => ({ accepted: true, operation_id: null })),
}));
vi.mock("$shared/ipc/bindings", async () => {
  const { mockBindings } = await import("$shared/testing/bindings");
  const { accountFixture } = await import("$shared/testing/account");
  return mockBindings({
    accountGet: vi.fn(async () => ({
      account: accountFixture({ available: native.available }),
      fault: null,
      retry_after: null,
    })),
    runCommand: native.runCommand,
  });
});

test("retrying the account card keeps the current settings search", async () => {
  await page.viewport(400, 900);
  vi.mocked(loadIdentity).mockRejectedValueOnce(new Error("load failed"));
  const screen = await render(SettingsNavigation);
  const retry = screen.getByRole("button", { name: /Zephium account.*Try again/u });
  await expect.element(retry).toBeVisible();
  const search = screen.getByRole("searchbox");
  await search.fill("theme");
  await retry.click();
  await expect.element(screen.getByRole("button", { name: /^Sign in/u })).toBeVisible();
  await expect.element(search).toHaveValue("theme");
  expect(screen.container.querySelector('[aria-current="page"]')).toBeNull();
  expect(catalog.loaded).toBe(false);
  await screen.unmount();
  settings.select("general");
});

test("a late icon cannot replace a focused section or shift its label", async () => {
  await page.viewport(400, 900);
  let ready!: () => void;
  const gate = new Promise<void>((done) => {
    ready = done;
  });
  vi.mocked(loadSectionIcons).mockImplementationOnce(async () => {
    await gate;
    return import("../components/section-icons");
  });
  const screen = await render(SettingsNavigation);
  const target = screen.getByRole("button", { name: "Appearance" }).element() as HTMLElement;
  expect(target.querySelector("svg")).toBeNull();
  const start = screen
    .getByText("Appearance", { exact: true })
    .element()
    .getBoundingClientRect().left;
  target.focus();
  target.click();
  flushSync();
  expect(target.getAttribute("aria-current")).toBe("page");
  ready();
  await expect.poll(() => target.querySelector("svg")).not.toBeNull();
  await expect.poll(() => target.hasAttribute("data-gliding")).toBe(false);
  expect(document.activeElement).toBe(target);
  expect(
    screen.getByText("Appearance", { exact: true }).element().getBoundingClientRect().left,
  ).toBe(start);
  expect(catalog.loaded).toBe(false);
  await screen.unmount();
  settings.select("general");
});

test("missing icons leave the links usable and reopening loads them again", async () => {
  vi.mocked(loadSectionIcons).mockRejectedValueOnce(new Error("load failed"));
  const screen = await render(SettingsNavigation);
  const button = screen.getByRole("button", { name: "Appearance" });
  await button.click();
  expect(settings.section()).toBe("appearance");
  await expect.poll(() => button.element().hasAttribute("data-gliding")).toBe(false);
  expect(button.element().getAttribute("aria-current")).toBe("page");
  expect(button.element().querySelector("svg")).toBeNull();
  await screen.unmount();
  const again = await render(SettingsNavigation);
  await expect
    .poll(() => again.container.querySelector('[aria-current="page"] svg'))
    .not.toBeNull();
  await again.unmount();
  settings.select("general");
});

test("the current page's plate travels to the page chosen next", async () => {
  await page.viewport(400, 900);
  const screen = await render(SettingsNavigation);
  const items = [...screen.container.querySelectorAll<HTMLElement>(".settings-nav-item")];
  const current = items.find((item) => item.getAttribute("aria-current") === "page")!;
  const next = items.at(-1)!;
  expect(next).not.toBe(current);

  next.click();
  flushSync();
  const glides = screen.container.querySelectorAll<HTMLElement>(".selection-glide");
  expect(glides).toHaveLength(1);
  expect(next.getAttribute("aria-current")).toBe("page");
  expect(next.hasAttribute("data-gliding")).toBe(true);
  await expect.poll(() => glides[0]!.isConnected, { timeout: 2000 }).toBe(false);
  expect(next.hasAttribute("data-gliding")).toBe(false);
});

test("the browser can show the settings column without loading the field catalog", async () => {
  const screen = await render(SettingsNavigation);
  await expect.element(screen.getByRole("navigation", { name: "Settings" })).toBeVisible();
  expect(catalog.loaded).toBe(false);
  await screen.unmount();
});

test("the identity card opens Account and holds the plate while it is current", async () => {
  await page.viewport(400, 900);
  settings.select("general");
  const screen = await render(SettingsNavigation);
  const card = screen.getByRole("button", { name: /^Sign in/u });
  await expect.element(card).toBeVisible();
  const groups = [...screen.container.querySelectorAll(".settings-nav-group h2")].map(
    (heading) => heading.textContent,
  );
  expect(groups).toEqual(["Browser", "Work", "App"]);
  expect(screen.container.textContent).not.toContain("Plugins");

  await card.click();
  expect(settings.section()).toBe("account");
  expect(card.element().getAttribute("aria-current")).toBe("page");
  expect(screen.container.querySelectorAll('[aria-current="page"]')).toHaveLength(1);
  await screen.unmount();
  settings.select("general");
});

test("the identity card is gone where accounts are unavailable", async () => {
  native.available = false;
  vi.mocked(commands.accountGet).mockClear();
  const screen = await render(SettingsNavigation);
  await expect.poll(() => vi.mocked(commands.accountGet).mock.calls.length).toBeGreaterThan(0);
  await expect.poll(() => screen.container.querySelector(".identity-slot")).toBeNull();
  native.available = true;
  await screen.unmount();
});

test("Extensions opens the extension manager instead of a settings section", async () => {
  await page.viewport(400, 900);
  const screen = await render(SettingsNavigation);
  const button = screen.getByRole("button", { name: "Extensions" });
  await expect.element(button).toBeVisible();
  await button.click();
  expect(native.runCommand).toHaveBeenCalledExactlyOnceWith("browser.extensions");
  expect(screen.container.querySelector('[aria-current="page"]')).not.toBe(button.element());
  await screen.unmount();
});
