import { afterEach, expect, test, vi } from "vitest";
import { page, userEvent } from "vitest/browser";
import { render } from "vitest-browser-svelte";
import "$styles/global.css";
import type { AutomationDraft } from "$shared/ipc/bindings";
import { IS_MAC } from "$shared/platform";
import { watchProposal, type AutomationProposal } from "$domain/automations";
import ReviewCard from "../components/ReviewCard.svelte";
import { DESKS } from "$shared/testing/automations";

afterEach(() => document.body.replaceChildren());

const weekly: AutomationProposal = {
  name: "Weekly review",
  trigger: { version: "v1", trigger: { kind: "schedule", hour: 9, minute: 0, weekdays: [1] } },
  recipe: { version: "v1", instruction: "Write up last week.", desk: "" },
  grants: [],
  summary: "Write up last week.",
};
const approve = () =>
  userEvent.keyboard(IS_MAC ? "{Meta>}{Enter}{/Meta}" : "{Control>}{Enter}{/Control}");

test("the trigger, time and desk change inline, and the approval sends only what is shown", async () => {
  const onconfirm = vi.fn<(draft: AutomationDraft) => void>();
  await render(ReviewCard, {
    proposal: weekly,
    desks: DESKS,
    desk: "desk-launch",
    onconfirm,
    oncancel: () => {},
  });
  const card = page.getByRole("region", { name: "New automation" });
  await expect.element(card).toHaveFocus();
  await expect.element(card.getByText(/^Every Monday at 9/)).toBeVisible();

  await card.getByRole("button", { name: "Change" }).click();
  await card.getByRole("radio", { name: "Some days" }).click();
  await card.getByRole("button", { name: /^Wed/ }).click();
  await card.getByLabelText("Time").fill("07:30");
  await expect.element(card.getByText(/^Mon.* and Wed.* at 7:30/)).toBeVisible();

  const desk = card.getByRole("group", { name: "Desk" });
  await desk.getByRole("button", { name: "Pricing research" }).click();
  await expect
    .element(desk.getByRole("button", { name: "Pricing research" }))
    .toHaveAttribute("aria-pressed", "true");
  await expect
    .element(card.getByRole("switch", { name: "Keep running in the cloud" }))
    .toBeDisabled();
  await expect.element(card.getByText(/Comes with Pro/)).toBeVisible();

  (card.element() as HTMLElement).focus();
  await approve();
  expect(onconfirm).toHaveBeenCalledExactlyOnceWith({
    name: "Weekly review",
    enabled: true,
    trigger: {
      version: "v1",
      trigger: { kind: "schedule", hour: 7, minute: 30, weekdays: [1, 3] },
    },
    recipe: { version: "v1", instruction: "Write up last week.", desk: "desk-pricing" },
    location: "local",
    grants: [],
  });
});

test("a page that is not https, a blank name or no desk keeps it off", async () => {
  const onconfirm = vi.fn();
  const oncancel = vi.fn();
  await render(ReviewCard, {
    proposal: watchProposal("https://stripe.com/pricing", "Stripe pricing", "Watch it."),
    desks: [],
    onconfirm,
    oncancel,
  });
  const card = page.getByRole("region", { name: "New automation" });
  await expect.element(card.getByText("When stripe.com changes")).toBeVisible();
  await expect.element(card.getByText("Reads stripe.com without your sign-in.")).toBeVisible();
  await expect.element(card.getByText(/This space has no desk yet/)).toBeVisible();
  await expect.element(card.getByRole("button", { name: /Turn on/ })).toBeDisabled();

  await card.getByRole("button", { name: "Change" }).click();
  await card.getByRole("textbox", { name: "Page" }).fill("http://stripe.com/pricing");
  await expect
    .element(card.getByText("Use a page address that starts with https://").first())
    .toBeVisible();

  await card.getByRole("textbox", { name: "Name" }).fill("  ");
  (card.element() as HTMLElement).focus();
  await approve();
  expect(onconfirm).not.toHaveBeenCalled();
  await userEvent.keyboard("{Escape}");
  expect(oncancel).toHaveBeenCalledOnce();
});

test("an edit keeps a paused automation paused and says why native refused", async () => {
  const onconfirm = vi.fn<(draft: AutomationDraft) => void>();
  await render(ReviewCard, {
    proposal: { ...weekly, recipe: { ...weekly.recipe, desk: "desk-pricing" } },
    desks: DESKS,
    desk: "desk-launch",
    mode: "edit",
    enabled: false,
    refusal: "It changed meanwhile. What you see now is the latest.",
    onconfirm,
    oncancel: () => {},
  });
  const card = page.getByRole("region", { name: "Edit automation" });
  await expect.element(card.getByRole("alert")).toHaveTextContent(/changed meanwhile/);
  await card.getByRole("button", { name: /Save/ }).click();
  expect(onconfirm.mock.calls[0]![0]).toMatchObject({
    enabled: false,
    recipe: { desk: "desk-pricing" },
  });
});
