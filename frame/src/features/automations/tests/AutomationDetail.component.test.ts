import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { page } from "vitest/browser";
import { render } from "vitest-browser-svelte";
import "$styles/global.css";
import type { AutomationCall, InboxCallV1 } from "$shared/ipc/bindings";
import { AREA, PROFILE, fakeNative, needsInbox } from "$shared/testing/automations";

const host = vi.hoisted(() => ({
  automation: null as null | ((call: AutomationCall) => Promise<unknown>),
  inbox: null as null | ((call: InboxCallV1) => Promise<unknown>),
}));
vi.mock("$shared/ipc/bindings", async () => {
  const { mockBindings } = await import("$shared/testing/bindings");
  return mockBindings({
    automationCall: (_profile, _area, call) => host.automation!(call) as never,
    inboxCall: (_profile, call) => host.inbox!(call) as never,
  });
});

const { AutomationsSession } = await import("$domain/automations");
const { default: AutomationDetail } = await import("../components/AutomationDetail.svelte");

let native: ReturnType<typeof fakeNative>;
let session: InstanceType<typeof AutomationsSession>;

beforeEach(async () => {
  native = fakeNative();
  host.automation = native.call;
  host.inbox = needsInbox(null);
  session = new AutomationsSession(PROFILE, AREA);
  await session.start();
});

afterEach(() => {
  session.dispose();
  document.body.replaceChildren();
});

const mount = (id: string, props: Record<string, unknown> = {}) =>
  render(AutomationDetail, {
    session,
    automation: session.find(id)!,
    phase: session.state(session.find(id)!),
    desk: "Pricing research",
    now: new Date(),
    onedit: () => {},
    ondeleted: () => {},
    ...props,
  });

test("the living result leads, with what changed marked, and the runs follow newest first", async () => {
  await mount("a-stripe");
  await expect
    .element(page.getByRole("heading", { level: 1, name: "Stripe pricing" }))
    .toBeVisible();
  await expect
    .element(page.getByText("When stripe.com changes · on Pricing research · Checks every 15 min"))
    .toBeVisible();
  await expect.element(page.getByText("Pro $20 per seat / month")).toBeVisible();
  await expect.element(page.getByText("Pro $25 per seat / month", { exact: true })).toBeVisible();
  const runs = page.getByRole("listitem");
  await expect.element(runs.nth(0)).toHaveTextContent(/Done.*Pro plan now \$25 per seat/);
  await expect.element(runs.nth(2)).toHaveTextContent(/First look taken/);
  // Where it runs is said once for the automation, not on every run.
  await expect.element(runs.nth(0)).not.toHaveTextContent(/This Mac|This PC/);
  await expect.element(page.getByText(/^(This Mac|This PC)$/u)).toBeVisible();
  await expect
    .element(page.getByRole("switch", { name: "Keep running in the cloud" }))
    .toBeDisabled();
});

test("Run now and Pause go to native with the revision shown; a refusal is said in words", async () => {
  await mount("a-stripe");
  native.refuseNext({ kind: "error", error: "executor_unavailable" });
  await page.getByRole("button", { name: "Run now" }).click();
  await expect.element(page.getByRole("alert")).toHaveTextContent(/Agent runs aren’t ready yet/);

  await page.getByRole("button", { name: "Pause" }).click();
  await expect
    .poll(() => native.calls.find((call) => call.kind === "set_enabled"))
    .toEqual({ kind: "set_enabled", id: "a-stripe", revision: 1, enabled: false });
  await expect.poll(() => session.find("a-stripe")?.draft.enabled).toBe(false);
});

test("Delete asks first; Keep leaves it, Delete removes it", async () => {
  const ondeleted = vi.fn();
  await mount("a-week", { ondeleted });
  await page.getByRole("button", { name: "Delete" }).click();
  await page.getByRole("button", { name: "Keep" }).click();
  expect(native.calls.some((call) => call.kind === "delete")).toBe(false);

  await page.getByRole("button", { name: "Delete" }).click();
  await page
    .getByRole("group", { name: /Delete it/ })
    .getByRole("button", { name: "Delete" })
    .click();
  await expect.poll(() => ondeleted.mock.calls.length).toBe(1);
  expect(native.calls.find((call) => call.kind === "delete")).toEqual({
    kind: "delete",
    id: "a-week",
    revision: 1,
  });
});

test("one waiting on the person says so and leads to where it is answered", async () => {
  const onwaiting = vi.fn();
  await mount("a-week", { phase: "waiting", onwaiting });
  await expect.element(page.getByText("Its last run waits on your answer.")).toBeVisible();
  await expect
    .element(page.getByText("Its result appears here after the first run."))
    .toBeVisible();
  await page.getByRole("button", { name: "Answer" }).click();
  expect(onwaiting).toHaveBeenCalledOnce();
});
