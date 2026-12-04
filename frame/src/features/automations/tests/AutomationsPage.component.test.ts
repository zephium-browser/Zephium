import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { page, userEvent } from "vitest/browser";
import { render } from "vitest-browser-svelte";
import "$styles/global.css";
import type { AutomationCall, InboxCallV1 } from "$shared/ipc/bindings";
import {
  AREA,
  DESKS,
  PROFILE,
  fakeDraft,
  fakeNative,
  needsInbox,
  scene,
} from "$shared/testing/automations";

const host = vi.hoisted(() => ({
  automation: null as null | ((call: AutomationCall) => Promise<unknown>),
  draft: null as null | ((text: string, area: string) => Promise<unknown>),
  inbox: null as null | ((call: InboxCallV1) => Promise<unknown>),
}));
vi.mock("$shared/ipc/bindings", async () => {
  const { mockBindings } = await import("$shared/testing/bindings");
  return mockBindings({
    automationCall: (_profile, _area, call) => host.automation!(call) as never,
    automationDraft: (text, area) => host.draft!(text, area) as never,
    inboxCall: (_profile, call) => host.inbox!(call) as never,
  });
});

const { automationWatch } = await import("$session/automation-watch.svelte");
const { default: AutomationsPage } = await import("../components/AutomationsPage.svelte");

let native: ReturnType<typeof fakeNative>;
let drafts: ReturnType<typeof fakeDraft>;
const settle = () => new Promise((resolve) => setTimeout(resolve, 60));

beforeEach(() => {
  native = fakeNative();
  host.automation = native.call;
  drafts = fakeDraft();
  host.draft = drafts.answer;
  host.inbox = needsInbox(null);
});

afterEach(() => {
  document.body.replaceChildren();
  delete document.documentElement.dataset.theme;
  automationWatch.take();
});

const mount = (props: Record<string, unknown> = {}) =>
  render(AutomationsPage, {
    profile: PROFILE,
    area: AREA,
    desks: DESKS,
    desk: "desk-launch",
    onback: () => {},
    ...props,
  });

test("a template becomes a review, and only Turn on creates it", async () => {
  native = fakeNative({ ...scene(), items: [] });
  host.automation = native.call;
  await mount();
  await expect.element(page.getByText("No automations yet.", { exact: false })).toBeVisible();

  await page.getByRole("button", { name: /Weekly review/ }).click();
  const review = page.getByRole("region", { name: "New automation" });
  await expect.element(review).toBeVisible();
  await expect.element(review.getByText(/Every Monday at 9/)).toBeVisible();
  await expect.element(review.getByText("Asks before sending anything.")).toBeVisible();
  await expect.element(review.getByRole("textbox", { name: "Name" })).toHaveValue("Weekly review");
  expect(native.calls.some((call) => call.kind === "create")).toBe(false);

  await review.getByRole("button", { name: /Turn on/ }).click();
  await expect
    .element(page.getByRole("heading", { level: 1, name: "Weekly review" }))
    .toBeVisible();
  const writes = native.calls.filter(
    (call) => call.kind === "create" || call.kind === "update" || call.kind === "set_enabled",
  );
  // Made off, then turned on, which is what grants it.
  expect(writes.map((call) => call.kind)).toEqual(["create", "set_enabled"]);
  expect(writes[0]).toMatchObject({
    kind: "create",
    draft: {
      name: "Weekly review",
      enabled: false,
      location: "local",
      recipe: { desk: "desk-launch" },
      trigger: { trigger: { kind: "schedule", hour: 9, minute: 0, weekdays: [1] } },
    },
  });
  expect(writes[1]).toMatchObject({ kind: "set_enabled", enabled: true });
  // A template is a ready proposal: no model is asked.
  expect(drafts.texts).toHaveLength(0);
});

test("a native draft refusal is said calmly under the field, each kind in its own words", async () => {
  await mount();
  const field = page.getByRole("textbox", { name: "Ask Zephium to build an automation" });
  for (const [refusal, words] of [
    ["trigger_unavailable", /can’t start an automation that way yet/],
    ["model_refused", /won’t build that one/],
    ["invalid", /couldn’t read that as an automation/],
  ] as const) {
    drafts.refuseNext(refusal);
    await field.fill(`Ping me whenever the moon is full ${refusal}`);
    await userEvent.keyboard("{Enter}");
    const note = page.getByRole("status").filter({ hasText: words });
    await expect.element(note).toBeVisible();
    await expect
      .element(page.getByRole("region", { name: "New automation" }))
      .not.toBeInTheDocument();
    expect(field.element().getAttribute("aria-invalid")).not.toBe("true");
  }
  expect(native.calls.some((call) => call.kind === "create")).toBe(false);
  await field.fill("Ping me at 9");
  await expect
    .element(page.getByRole("status").filter({ hasText: /won’t build/ }))
    .not.toBeInTheDocument();
});

test("a malformed native draft is unavailable, never a review", async () => {
  host.draft = async () => ({ status: "ok", data: { name: 4, trigger: null } });
  await mount();
  const field = page.getByRole("textbox", { name: "Ask Zephium to build an automation" });
  await field.fill("Every Monday at 9, review my week");
  await userEvent.keyboard("{Enter}");
  await expect.element(page.getByRole("status")).toHaveTextContent(/./);
  await expect
    .element(page.getByRole("region", { name: "New automation" }))
    .not.toBeInTheDocument();
});

test("a refused Turn on leaves the new automation off, with the reason on its page", async () => {
  native = fakeNative({ ...scene(), items: [] });
  host.automation = async (call) =>
    call.kind === "set_enabled" ? { kind: "error", error: "grant_required" } : native.call(call);
  await mount();
  await page.getByRole("button", { name: /Weekly review/ }).click();
  await page
    .getByRole("region", { name: "New automation" })
    .getByRole("button", { name: /Turn on/ })
    .click();
  await expect
    .element(page.getByRole("heading", { level: 1, name: "Weekly review" }))
    .toBeVisible();
  expect(native.items.at(-1)?.draft.enabled).toBe(false);
  await expect.element(page.getByRole("alert")).toBeVisible();
});

test("the list says when Rust runs each next and reads no runs for it", async () => {
  const tomorrow = new Date();
  tomorrow.setDate(tomorrow.getDate() + 1);
  tomorrow.setHours(7, 15, 0, 0);
  native = fakeNative({
    ...scene(),
    runs: new Map(),
    next: new Map([["a-issues", String(tomorrow.getTime())]]),
  });
  host.automation = native.call;
  await mount();
  await expect
    .element(page.getByRole("button", { name: /^New Zephium issues,/ }))
    .toHaveTextContent(/Next Tomorrow 7:15/);
  expect(native.calls.some((call) => call.kind === "runs")).toBe(false);
});

test("typed words are reviewed, Esc cancels with the words kept, and a refusal is said", async () => {
  await mount();
  const field = page.getByRole("textbox", { name: "Ask Zephium to build an automation" });
  await field.fill("   ");
  await userEvent.keyboard("{Enter}");
  await expect
    .element(page.getByRole("region", { name: "New automation" }))
    .not.toBeInTheDocument();

  await field.fill("Watch https://stripe.com/pricing for changes");
  await userEvent.keyboard("{Enter}");
  const review = page.getByRole("region", { name: "New automation" });
  await expect.element(review.getByText("When stripe.com changes")).toBeVisible();
  await expect.element(review.getByText("Reads stripe.com without your sign-in.")).toBeVisible();
  await userEvent.keyboard("{Escape}");
  await expect.element(field).toHaveValue("Watch https://stripe.com/pricing for changes");

  await userEvent.click(field);
  await userEvent.keyboard("{Enter}");
  native.refuseNext({ kind: "error", error: "capacity" });
  await page.getByRole("button", { name: /Turn on/ }).click();
  await expect.element(page.getByRole("alert")).toHaveTextContent(/more than Zephium can take on/);
  await expect.element(page.getByRole("region", { name: "New automation" })).toBeVisible();
});

test("rows tell trigger, next run, last result and state; the needs-you source marks one", async () => {
  host.inbox = needsInbox("a-week");
  await mount();
  const stripe = page.getByRole("button", { name: /^Stripe pricing,/ });
  await expect
    .element(stripe)
    .toHaveTextContent(/When stripe.com changes · Pro plan now \$25 per seat/);
  await expect.element(stripe).toHaveTextContent(/Checks every 15 min/);
  await expect
    .element(page.getByRole("button", { name: /^Weekly review,/ }))
    .toHaveAttribute("data-state", "waiting");
  await expect
    .element(page.getByRole("button", { name: /^New Zephium issues,/ }))
    .toHaveAttribute("data-state", "running");
  await expect
    .element(page.getByRole("button", { name: /^Competitor news,/ }))
    .toHaveTextContent(/Paused/);

  (stripe.element() as HTMLElement).focus();
  await userEvent.keyboard("{ArrowDown}");
  await expect.element(page.getByRole("button", { name: /^Weekly review,/ })).toHaveFocus();
  await userEvent.keyboard("{Enter}");
  await expect
    .element(page.getByRole("heading", { level: 1, name: "Weekly review" }))
    .toBeVisible();
  await expect.element(page.getByText("Its last run waits on your answer.")).toBeVisible();
  await userEvent.keyboard("{Escape}");
  await expect.element(page.getByRole("heading", { level: 1, name: "Automations" })).toBeVisible();
});

test("Watch this arrives as a page-change review, never as a running watch", async () => {
  await mount();
  await expect.element(page.getByRole("button", { name: /^Stripe pricing,/ })).toBeVisible();
  automationWatch.ask(
    "https://linear.app/changelog",
    "Linear changelog",
    "Watch linear.app and tell me what changed.",
  );
  const review = page.getByRole("region", { name: "New automation" });
  await expect.element(review.getByText("When linear.app changes")).toBeVisible();
  await expect
    .element(review.getByRole("textbox", { name: "Name" }))
    .toHaveValue("Linear changelog");
  expect(native.calls.some((call) => call.kind === "create")).toBe(false);
  expect(automationWatch.asked).toBeNull();

  await userEvent.keyboard("{Escape}");
  automationWatch.ask("http://example.com/", "Plain", "Watch it.");
  await settle();
  expect(automationWatch.asked).toBeNull();
  await expect
    .element(page.getByRole("region", { name: "New automation" }))
    .not.toBeInTheDocument();
});

test("a private window says nothing runs there", async () => {
  await mount({ profile: null });
  await expect.element(page.getByText("Automations don’t run in a private window.")).toBeVisible();
});

const look = async (theme: "light" | "dark", name: string) => {
  await settle();
  await page.screenshot({ path: `../../../../../target/look/automations/${name}-${theme}.png` });
};

for (const theme of ["light", "dark"] as const)
  test(`the Automations page, ${theme}`, async () => {
    document.documentElement.dataset.theme = theme;
    document.body.style.background = "var(--color-page)";
    host.inbox = needsInbox("a-week");
    await page.viewport(960, 900);
    await mount();
    await expect.element(page.getByRole("button", { name: /^Stripe pricing,/ })).toBeVisible();
    await look(theme, "list");

    drafts.refuseNext("trigger_unavailable");
    const field = page.getByRole("textbox", { name: "Ask Zephium to build an automation" });
    await field.fill("Ping me whenever the moon is full");
    await userEvent.keyboard("{Enter}");
    await expect
      .element(
        page.getByRole("status").filter({ hasText: /can’t start an automation that way yet/ }),
      )
      .toBeVisible();
    await settle();
    await page.screenshot({
      path: `../../../../../target/look/round-c/automations-draft-refused-${theme}.png`,
    });
    await field.fill("");

    await page.getByRole("button", { name: /Morning brief/ }).click();
    await page.getByRole("button", { name: "Change" }).click();
    await look(theme, "review");
    await userEvent.keyboard("{Escape}");

    await page.getByRole("button", { name: /^Stripe pricing,/ }).click();
    await expect
      .element(page.getByText("Pro — $25 per seat / month", { exact: false }))
      .toBeVisible();
    await look(theme, "detail");
  });
