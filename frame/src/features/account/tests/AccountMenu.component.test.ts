import { expect, test, vi } from "vitest";
import { page } from "vitest/browser";
import { render } from "vitest-browser-svelte";
import type { AccountV1, ProfileEntryView, ProfilesView } from "$shared/ipc/bindings";
import { accountFixture, usageFixture } from "$shared/testing/account";
import { installAirspaceCuts } from "$session/airspace.svelte";
import AccountMenuStage from "./AccountMenuStage.svelte";
import AccountMenuTopBarStage from "./AccountMenuTopBarStage.svelte";

const native = vi.hoisted(() => ({
  account: null as unknown as AccountV1,
  profiles: null as unknown as ProfilesView,
  command: vi.fn(async (_id: string) => ({ operation_id: "op", accepted: true })),
  switch: vi.fn(async (_id: string) => ({ status: "ok", data: null })),
  airspace: vi.fn(async (_key: string, _rects: unknown[]) => true),
}));

vi.mock("$shared/ipc/bindings", async () => {
  const { mockBindings } = await import("$shared/testing/bindings");
  return mockBindings({
    accountGet: vi.fn(async () => ({ account: native.account, fault: null, retry_after: null })),
    profilesGet: vi.fn(async () => ({ status: "ok" as const, data: native.profiles })),
    profilesSwitch: native.switch as never,
    runCommand: native.command as never,
    airspaceCuts: native.airspace as never,
  });
});

vi.mock("$domain/keymap", () => ({
  keymap: { all: () => [{ id: "browser.settings", accelerator: "CmdOrCtrl+," }] },
}));

const ID = (n: number) => `01J${String(n).padStart(23, "0")}`;
const entry = (n: number, name: string, color: number): ProfileEntryView => ({
  id: ID(n),
  name,
  kind: n === 1 ? "default" : "named",
  avatar: { style: "initials", color, symbol: 0, revision: 1 },
});
const solo = [entry(1, "Ada Lovelace", 1)];
const three = [solo[0]!, entry(2, "Work", 4), entry(3, "Side Project", 8)];

const shots = "../../../../../target/look/account-menu";
const settle = (ms = 500) => new Promise((done) => setTimeout(done, ms));

async function shoot(name: string) {
  for (const theme of ["dark", "light"]) {
    document.documentElement.dataset.theme = theme;
    await settle();
    await page.screenshot({ path: `${shots}/${name}-${theme}.png` });
  }
  document.documentElement.dataset.theme = "dark";
}

async function open(account: AccountV1, profiles: ProfileEntryView[], name = "Account") {
  native.account = account;
  native.profiles = { current: ID(1), private: false, profiles };
  const screen = await render(AccountMenuStage);
  await settle(200);
  await screen.getByRole("button", { name, exact: true }).click();
  await expect.element(page.getByRole("menuitem", { name: /^Settings/u })).toBeVisible();
  await expect.poll(() => document.querySelector<HTMLElement>(".work-menu")?.inert).toBe(false);
  return screen;
}

const signedIn = accountFixture({
  signed_in: true,
  email: "ada@example.com",
  plan: "pro",
  usage: usageFixture(),
});

async function openTopBar(account: AccountV1, profiles: ProfileEntryView[]) {
  native.account = account;
  native.profiles = { current: ID(1), private: false, profiles };
  const screen = await render(AccountMenuTopBarStage);
  await settle(100);
  await screen.getByRole("button", { name: "Account", exact: true }).click();
  await expect.element(page.getByRole("menuitem", { name: /^Settings/u })).toBeVisible();
  await expect.poll(() => document.querySelector<HTMLElement>(".work-menu")?.inert).toBe(false);
  await settle(350);
  return screen;
}

function panelGeometry() {
  const menu = document.querySelector<HTMLElement>(".work-menu")!;
  const trigger = document.querySelector<HTMLElement>(".work-case")!;
  return { menu, panel: menu.getBoundingClientRect(), trigger: trigger.getBoundingClientRect() };
}

test("the top bar account menu opens down, right-aligned to its trigger inside the window", async () => {
  await page.viewport(520, 420);
  const screen = await openTopBar(signedIn, three);
  const { menu, panel, trigger } = panelGeometry();
  expect(getComputedStyle(menu).position).toBe("fixed");
  expect(panel.left).toBeGreaterThanOrEqual(8 - 0.5);
  expect(panel.right).toBeLessThanOrEqual(520 - 8 + 0.5);
  expect(panel.top).toBeGreaterThanOrEqual(trigger.bottom + 7.5);
  expect(panel.bottom).toBeLessThanOrEqual(420 - 8 + 0.5);
  expect(panel.width).toBeGreaterThanOrEqual(232);
  expect(panel.width).toBeLessThanOrEqual(320);
  expect(Math.abs(panel.right - trigger.right)).toBeLessThanOrEqual(1);
  for (const item of document.querySelectorAll<HTMLElement>('[role="menuitem"]')) {
    const rect = item.getBoundingClientRect();
    expect(rect.left).toBeGreaterThanOrEqual(panel.left - 0.5);
    expect(rect.right).toBeLessThanOrEqual(panel.right + 0.5);
  }
  await screen.unmount();
});

test("the account menu stays clamped at a narrow width and follows a resize", async () => {
  await page.viewport(360, 300);
  const screen = await openTopBar(signedIn, three);
  const first = panelGeometry();
  expect(first.panel.left).toBeGreaterThanOrEqual(8 - 0.5);
  expect(first.panel.right).toBeLessThanOrEqual(360 - 8 + 0.5);
  expect(first.panel.width).toBeLessThanOrEqual(320);
  expect(first.panel.top).toBeGreaterThanOrEqual(first.trigger.bottom + 7.5);
  expect(first.panel.bottom).toBeLessThanOrEqual(300 - 8 + 0.5);
  expect(getComputedStyle(first.menu).overflowY).toBe("auto");

  await page.viewport(480, 360);
  await expect
    .poll(() => {
      const rect = document.querySelector<HTMLElement>(".work-menu")!.getBoundingClientRect();
      return rect.right <= 480 - 8 + 0.5 && rect.bottom <= 360 - 8 + 0.5;
    })
    .toBe(true);
  const resized = panelGeometry();
  expect(resized.panel.left).toBeGreaterThanOrEqual(8 - 0.5);
  expect(resized.panel.bottom).toBeLessThanOrEqual(360 - 8 + 0.5);
  await screen.unmount();
});

test("the sidebar account menu opens up and stays inside the window", async () => {
  await page.viewport(520, 420);
  const screen = await open(signedIn, three);
  await settle(350);
  const { panel, trigger } = panelGeometry();
  expect(panel.left).toBeGreaterThanOrEqual(8 - 0.5);
  expect(panel.right).toBeLessThanOrEqual(520 - 8 + 0.5);
  expect(panel.top).toBeGreaterThanOrEqual(8 - 0.5);
  expect(panel.bottom).toBeLessThanOrEqual(trigger.top - 7.5);
  expect(Math.abs(panel.left - trigger.left)).toBeLessThanOrEqual(1);
  await screen.unmount();
});

test("the account menu's keyed airspace cut follows its clamped rect on resize", async () => {
  await page.viewport(520, 420);
  const dispose = installAirspaceCuts();
  native.airspace.mockClear();
  try {
    const screen = await openTopBar(signedIn, three);
    const { panel } = panelGeometry();
    type Cut = { x: number; y: number; width: number; height: number };
    const cuts = () =>
      native.airspace.mock.calls.filter(([key]) => key === "popovers").map(([, rects]) => rects);
    await expect
      .poll(() => {
        const last = cuts().at(-1) as Cut[] | undefined;
        return last?.length === 1 && Math.abs(last[0]!.x - panel.left) <= 1;
      })
      .toBe(true);
    const last = cuts().at(-1) as Cut[];
    expect(last[0]!.x).toBeCloseTo(panel.left, 0);
    expect(last[0]!.y).toBeCloseTo(panel.top, 0);
    expect(last[0]!.width).toBeCloseTo(panel.width, 0);
    expect(last[0]!.height).toBeCloseTo(panel.height, 0);
    expect(native.airspace.mock.calls.every(([key]) => key === "popovers")).toBe(true);

    await page.viewport(360, 300);
    await expect
      .poll(() => {
        const last = cuts().at(-1) as Cut[] | undefined;
        const rect = document.querySelector<HTMLElement>(".work-menu")!.getBoundingClientRect();
        return (
          last?.[0] !== undefined &&
          Math.abs(last[0].x - rect.left) <= 1 &&
          Math.abs(last[0].width - rect.width) <= 1 &&
          Math.abs(last[0].height - rect.height) <= 1
        );
      })
      .toBe(true);
    await screen.unmount();
  } finally {
    dispose();
  }
});

test("the menu leads with who you are, then account, models and settings", async () => {
  await page.viewport(520, 420);
  native.command.mockClear();
  const screen = await open(signedIn, three);

  const items = page.getByRole("menuitem").all();
  expect(
    items.map(
      (item) => item.element().getAttribute("aria-label") ?? item.element().textContent?.trim(),
    ),
  ).toEqual([
    "Ada Lovelace — Profile Settings",
    "Switch to Work",
    "Switch to Side Project",
    "Account — ada@example.com",
    "Models",
    expect.stringContaining("Settings"),
  ]);
  await expect
    .element(page.getByRole("menuitem", { name: /^Account/u }))
    .toHaveTextContent(/ada@example\.com.*Pro.*42% used/u);
  await expect
    .element(page.getByRole("meter", { name: "Included usage used" }))
    .toHaveAttribute("aria-valuenow", "42");
  expect(page.getByText("History").query()).toBeNull();
  expect(page.getByText("Downloads").query()).toBeNull();

  await page.getByRole("menuitem", { name: /Profile Settings/u }).click();
  expect(native.command).toHaveBeenLastCalledWith("settings.profiles");
  await screen.getByRole("button", { name: "Account", exact: true }).click();
  await page.getByRole("menuitem", { name: "Models" }).click();
  expect(native.command).toHaveBeenLastCalledWith("settings.ai");
  await screen.getByRole("button", { name: "Account", exact: true }).click();
  await page.getByRole("menuitem", { name: /^Account/u }).click();
  expect(native.command).toHaveBeenLastCalledWith("settings.account");
  await screen.getByRole("button", { name: "Account", exact: true }).click();
  await page.getByRole("menuitem", { name: /^Settings/u }).click();
  expect(native.command).toHaveBeenLastCalledWith("browser.settings");
});

test("another profile is one click away", async () => {
  await page.viewport(520, 420);
  native.switch.mockClear();
  await open(signedIn, three);
  await page.getByRole("menuitem", { name: "Switch to Side Project" }).click();
  expect(native.switch).toHaveBeenCalledWith(ID(3));
});

test("a lone profile has no one to switch to, and signed out offers to sign in", async () => {
  await page.viewport(520, 420);
  await open(accountFixture(), solo);
  expect(page.getByRole("menuitem", { name: /Switch to/u }).query()).toBeNull();
  await expect
    .element(page.getByRole("menuitem", { name: "Sign in to Zephium", exact: true }))
    .toBeVisible();
  expect(page.getByRole("menuitem", { name: /^Account/u }).query()).toBeNull();
});

test("the menu is part of the keyboard", async () => {
  await page.viewport(520, 420);
  native.command.mockClear();
  const screen = await open(signedIn, solo);
  await expect.element(page.getByRole("menuitem", { name: /Profile Settings/u })).toHaveFocus();
  await expect
    .element(page.getByRole("button", { name: "Account", exact: true }))
    .toHaveAttribute("aria-expanded", "true");
  await page.getByRole("menuitem", { name: /Profile Settings/u }).click();
  await screen.getByRole("button", { name: "Account", exact: true }).click();
  const { userEvent } = await import("vitest/browser");
  await userEvent.keyboard("{Escape}");
  await expect
    .element(page.getByRole("button", { name: "Account", exact: true }))
    .toHaveAttribute("aria-expanded", "false");
});

test(
  "what the menu looks like, signed in and out, with one profile and three",
  { timeout: 90_000 },
  async () => {
    await page.viewport(520, 420);
    for (const [name, account, profiles] of [
      ["in-three", signedIn, three],
      ["in-one", signedIn, solo],
      ["out-three", accountFixture(), three],
      ["out-one", accountFixture(), solo],
      [
        "usage-high",
        accountFixture({
          signed_in: true,
          email: "ada@example.com",
          plan: "pro",
          usage: usageFixture({ used_percent: 91 }),
        }),
        three,
      ],
      [
        "usage-full",
        accountFixture({
          signed_in: true,
          email: "ada@example.com",
          plan: "pro",
          usage: usageFixture({ used_percent: 100 }),
        }),
        three,
      ],
      [
        "in-long",
        accountFixture({
          signed_in: true,
          email: "ada.lovelace@analytical-engine.example",
          plan: "pro",
          usage: usageFixture(),
        }),
        three,
      ],
    ] as const) {
      const screen = await open(account, [...profiles]);
      await shoot(name);
      await screen.unmount();
    }
  },
);
