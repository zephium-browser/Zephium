import "$styles/global.css";
import { beforeEach, expect, test, vi } from "vitest";
import { render } from "vitest-browser-svelte";
import { page, userEvent } from "vitest/browser";
import type { AccountReplyV1, AccountSubscriptionV1, AccountV1 } from "$shared/ipc/bindings";
import { accountFixture as account, usageFixture } from "$shared/testing/account";
import AccountPanel from "../components/AccountPanel.svelte";

// The Keychain wording is the macOS one.
vi.mock("$shared/platform", () => ({ IS_MAC: true, IS_WINDOWS: false }));

const native = vi.hoisted(() => ({
  get: vi.fn(),
  refresh: vi.fn(),
  send: vi.fn(),
  verify: vi.fn(),
  cancel: vi.fn(),
  signOut: vi.fn(),
  manage: vi.fn(),
  run: vi.fn(async () => ({ accepted: true, operation_id: null })),
}));
vi.mock("$shared/ipc/bindings", async () => {
  const { mockBindings } = await import("$shared/testing/bindings");
  return mockBindings({
    accountGet: native.get,
    accountRefresh: native.refresh,
    accountSendCode: native.send,
    accountVerify: native.verify,
    accountCancelCode: native.cancel,
    accountSignOut: native.signOut,
    accountManage: native.manage,
    runCommand: native.run,
    profilesGet: async () => ({ status: "ok" as const, data: null }),
    settingGet: async () => null,
  });
});

const reply = (value: AccountV1, fault: AccountReplyV1["fault"] = null): AccountReplyV1 => ({
  account: value,
  fault,
  retry_after: null,
});

const inFuture = (days: number) =>
  new Date(Date.now() + days * 86_400_000 - 3_600_000).toISOString();

const subscription = (overrides: Partial<AccountSubscriptionV1> = {}): AccountSubscriptionV1 => ({
  status: "inactive",
  plan: null,
  interval: null,
  paid_until: null,
  cancel_at_period_end: false,
  ...overrides,
});

const signedIn = (overrides: Partial<AccountV1> = {}) =>
  account({
    signed_in: true,
    email: "ada@example.com",
    name: "Ada Lovelace",
    plan: "free",
    usage: usageFixture({ resets_at: inFuture(9) }),
    subscription: subscription(),
    offers: [
      {
        kind: "plan",
        plan: "pro",
        interval: "monthly",
        name: "Zephium Pro",
        price: { amount_minor: 2000, currency: "usd" },
        features: [],
      },
    ],
    ...overrides,
  });

/** The server answers every read the same way unless a test says otherwise. */
function answer(value: AccountV1) {
  native.get.mockResolvedValue(reply(value));
  native.refresh.mockResolvedValue(reply(value));
}

beforeEach(async () => {
  for (const mock of Object.values(native)) mock.mockReset();
  native.run.mockResolvedValue({ accepted: true, operation_id: null });
  await page.viewport(420, 900);
});

// First, while nothing has answered yet in this file: the session keeps its last answer.
test("unreachable before any answer, the panel says so and tries again on request", async () => {
  native.get.mockRejectedValue(new Error("down"));
  native.refresh.mockRejectedValueOnce(new Error("down"));
  const screen = await render(AccountPanel);
  await expect.element(screen.getByText("Zephium can’t be reached right now.")).toBeVisible();
  native.refresh.mockResolvedValue(reply(signedIn()));
  await screen.getByRole("button", { name: "Try again" }).click();
  await expect.element(screen.getByText("Ada Lovelace")).toBeVisible();
});

test("opening Account reads the server again", async () => {
  answer(signedIn());
  await render(AccountPanel);
  await expect.poll(() => native.refresh).toHaveBeenCalledOnce();
});

test("signed out, the panel is the sign-in: an address, then the emailed code", async () => {
  answer(account());
  const waiting = account({ pending_email: "ada@example.com", resend_in: 60 });
  native.send.mockResolvedValue(reply(waiting));
  native.verify.mockResolvedValue(reply(signedIn()));
  const screen = await render(AccountPanel);

  await expect.element(screen.getByRole("heading", { name: "Sign in to Zephium" })).toBeVisible();
  const email = screen.getByLabelText("Email address");
  expect(email.element().hasAttribute("data-tool-focus")).toBe(true);
  await email.fill("ada@example.com");
  await screen.getByRole("button", { name: "Continue" }).click();
  expect(native.send).toHaveBeenCalledWith("ada@example.com");

  await screen.getByLabelText("Code").click();
  await userEvent.keyboard("123456");
  expect(native.verify).toHaveBeenLastCalledWith("123456");
  await expect.element(screen.getByText("Ada Lovelace")).toBeVisible();
});

test("a free plan shows its usage in credits, what resets when, and the way up", async () => {
  answer(signedIn());
  const screen = await render(AccountPanel);
  await expect.element(screen.getByText("Ada Lovelace")).toBeVisible();
  await expect.element(screen.getByText("ada@example.com")).toBeVisible();
  const plan = screen.getByRole("region", { name: "Plan" });
  await expect.element(plan).toHaveTextContent("Free");
  await expect.element(screen.getByText("42%")).toBeVisible();
  await expect.element(screen.getByText("Resets in 9 days")).toBeVisible();
  await expect.element(screen.getByRole("meter")).toHaveAttribute("aria-valuenow", "42");
  const usage = screen.getByRole("region", { name: "Usage" });
  await expect.element(usage).toHaveTextContent("Plan allowance used");
  await expect.element(usage).toHaveTextContent("84 of 200");
  await expect.element(usage).toHaveTextContent("Today");

  await screen.getByRole("button", { name: "Upgrade" }).click();
  expect(native.run).toHaveBeenLastCalledWith("settings.account");
  await screen.getByRole("button", { name: "Edit in Settings" }).click();
  expect(native.run).toHaveBeenLastCalledWith("settings.account");
  expect(screen.getByRole("button", { name: "Manage" }).query()).toBeNull();
});

test("a paid plan says when it renews, or when it ends, and opens its portal", async () => {
  const until = inFuture(20);
  const pro = signedIn({
    plan: "pro",
    subscription: subscription({
      status: "active",
      plan: "pro",
      interval: "monthly",
      paid_until: until,
    }),
  });
  answer(pro);
  native.manage.mockResolvedValue(reply({ ...pro, portal_open: true }));
  const screen = await render(AccountPanel);
  const plan = screen.getByRole("region", { name: "Plan" });
  await expect.element(plan).toHaveTextContent("Pro");
  await expect.element(plan).toHaveTextContent(/Renews /u);
  expect(screen.getByRole("button", { name: "Upgrade" }).query()).toBeNull();
  await screen.getByRole("button", { name: "Manage" }).click();
  expect(native.manage).toHaveBeenCalledOnce();
  await expect
    .element(screen.getByRole("button", { name: "Waiting for the portal…" }))
    .toBeDisabled();
});

test("a cancelled plan says when it ends", async () => {
  answer(
    signedIn({
      plan: "pro",
      subscription: subscription({
        status: "active",
        plan: "pro",
        paid_until: inFuture(5),
        cancel_at_period_end: true,
      }),
    }),
  );
  const screen = await render(AccountPanel);
  await expect.element(screen.getByRole("region", { name: "Plan" })).toHaveTextContent(/Ends /u);
});

test("a paused free allowance and a one-time allowance say so", async () => {
  answer(signedIn({ usage: usageFixture({ free_paused: true }) }));
  const screen = await render(AccountPanel);
  await expect
    .element(screen.getByRole("region", { name: "Plan" }))
    .toHaveTextContent("Free allowance used up for now");
  screen.unmount();

  answer(signedIn({ usage: usageFixture({ one_time: true, resets_at: inFuture(3) }) }));
  const again = await render(AccountPanel);
  await expect
    .element(again.getByRole("region", { name: "Plan" }))
    .toHaveTextContent("A one-time allowance");
  expect(again.getByText(/^Resets/u).query()).toBeNull();
});

test("without the server's credit size, no credit figure is shown, only the share used", async () => {
  answer(signedIn({ usage: usageFixture({ credit_units: null }) }));
  const screen = await render(AccountPanel);
  await expect.element(screen.getByText("42%")).toBeVisible();
  const usage = screen.getByRole("region", { name: "Usage" });
  await expect.element(usage).not.toHaveTextContent("Plan allowance used");
  await expect.element(usage).not.toHaveTextContent("Today");
});

test("unsettled charges, an update the server asks for and a Keychain fault are said plainly", async () => {
  answer(
    signedIn({
      update_required: true,
      vault_fault: true,
      unsettled: [
        {
          id: "r1",
          model_id: null,
          state: "held",
          charged: null,
          reserved: "1000",
          started_at: null,
        } as AccountV1["unsettled"][number],
      ],
    }),
  );
  native.signOut.mockResolvedValue(reply(account()));
  const screen = await render(AccountPanel);
  await expect
    .element(screen.getByText("A request ended before its charge was confirmed."))
    .toBeVisible();
  await expect
    .element(screen.getByText("Update Zephium to keep using your account."))
    .toBeVisible();
  await screen.getByRole("button", { name: "Update", exact: true }).click();
  expect(native.run).toHaveBeenLastCalledWith("settings.about");
  await expect
    .element(screen.getByText("can’t read your sign-in from the Keychain", { exact: false }))
    .toBeVisible();
  await screen.getByRole("button", { name: "Sign in again" }).click();
  expect(native.signOut).toHaveBeenCalledOnce();
  await expect.element(screen.getByLabelText("Email address")).toBeVisible();
});

test("offline after an answer, the last values stay with when they were true", async () => {
  native.get.mockResolvedValue(reply(signedIn()));
  // An answer that cannot be read leaves the last one standing.
  native.refresh.mockResolvedValue(reply({ ...signedIn(), version: 2 }));
  const screen = await render(AccountPanel);
  await expect.element(screen.getByText(/^As of .+ — Zephium can’t be reached$/u)).toBeVisible();
  await expect.element(screen.getByText("Ada Lovelace")).toBeVisible();
});

test("a system without accounts says so", async () => {
  answer(account({ available: false }));
  const screen = await render(AccountPanel);
  await expect.element(screen.getByText("Accounts aren’t available on this system.")).toBeVisible();
});

test("signing out returns the panel to the sign-in", async () => {
  answer(signedIn());
  native.signOut.mockResolvedValue(reply(account()));
  const screen = await render(AccountPanel);
  await screen.getByRole("button", { name: "Sign out" }).click();
  expect(native.signOut).toHaveBeenCalledOnce();
  await expect.element(screen.getByLabelText("Email address")).toBeVisible();
});
