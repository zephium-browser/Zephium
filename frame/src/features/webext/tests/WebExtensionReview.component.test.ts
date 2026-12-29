import { afterEach, expect, test, vi } from "vitest";
import { fromStore, writable } from "svelte/store";
import { render } from "vitest-browser-svelte";
import { page, userEvent } from "vitest/browser";
import type { WebExtensionReview as Review } from "$shared/ipc/bindings";
import "$styles/global.css";
import WebExtensionAccessPrompt from "../components/WebExtensionAccessPrompt.svelte";
import ExtensionPrompt from "../components/ExtensionPrompt.svelte";
import { loadAccess, loadReview } from "../components/prompts";
import WebExtensionReview from "../components/WebExtensionReview.svelte";

const copy = vi.hoisted(() => ({ localized: false }));
vi.mock("$shared/i18n/messages", async (importOriginal) => {
  const messages = await importOriginal<Record<string, unknown>>();
  return Object.fromEntries(
    Object.entries(messages).map(([key, message]) => [
      key,
      key.startsWith("webext_access_prompt_") && typeof message === "function"
        ? (...args: unknown[]) =>
            copy.localized
              ? `localized ${key}${key.endsWith("title") ? ` ${(args[0] as { name: string }).name}` : ""}`
              : Reflect.apply(message, undefined, args)
        : message,
    ]),
  );
});

vi.mock("../components/prompts", () => ({ loadAccess: vi.fn(), loadReview: vi.fn() }));

const actions = vi.hoisted(() => ({
  accessRequest: vi.fn(),
  confirm: vi.fn(async () => {}),
  cancel: vi.fn(),
  answerAccess: vi.fn(async () => {}),
}));

const answer = writable({ busy: false, error: null as string | null });
const response = fromStore(answer);

vi.mock("$domain/webext", () => ({
  webext: {
    ...actions,
    isConfirming: () => false,
    error: () => null,
    isAnswering: () => response.current.busy,
    accessError: () => response.current.error,
    named: () => null,
  },
}));
vi.mock("$session/sidebar-mode.svelte", () => ({
  COMPACT_WIDTH: 48,
  effectiveWidth: () => 320,
  expandBriefly: () => () => {},
  hasPanel: () => false,
}));

afterEach(() => {
  vi.clearAllMocks();
  answer.set({ busy: false, error: null });
  copy.localized = false;
});

const review: Review = {
  review_id: "displayed-review",
  id: "extension-id",
  name: "Fixture",
  version: "1.0",
  description: "",
  warnings: [],
  limitations: [],
  icon: null,
  update: false,
  from_file: false,
};

const access = {
  profile_id: "profile",
  request: "1",
  extension_id: "extension",
  warnings: [],
  permissions: [],
  patterns: [],
};

test("approval sends the nonce of the displayed review", async () => {
  render(WebExtensionReview, { review });
  await userEvent.click(page.getByRole("button", { name: "Add", exact: true }));
  expect(actions.confirm).toHaveBeenCalledExactlyOnceWith("displayed-review");
});

test("Escape cancels only the displayed review", async () => {
  render(WebExtensionReview, { review });
  await userEvent.keyboard("{Escape}");
  expect(actions.cancel).toHaveBeenCalledExactlyOnceWith("displayed-review");
});

test("limitations wait behind one line, apart from the access it asks for", async () => {
  render(WebExtensionReview, {
    review: {
      ...review,
      warnings: ["Manage your downloads"],
      limitations: ["Can't show its side panel"],
    },
  });
  const limits = page.getByRole("button", { name: "Some features may not work in Zephium" });
  await expect.element(limits).toHaveAttribute("aria-expanded", "false");
  await expect.element(page.getByText("Can't show its side panel")).not.toBeInTheDocument();
  await limits.click();
  await expect.element(page.getByText("Can't show its side panel")).toBeVisible();
});

test("no limitations adds no section", async () => {
  render(WebExtensionReview, { review });
  await expect
    .element(page.getByText("Some features may not work in Zephium"))
    .not.toBeInTheDocument();
});

test("failed access answers show an alert with retry and denial still available", async () => {
  answer.set({ busy: false, error: "Could not save access." });
  render(WebExtensionAccessPrompt, { request: access });
  await expect.element(page.getByRole("alert")).toHaveTextContent("Could not save access.");
  await expect.element(page.getByRole("button", { name: "Deny", exact: true })).toBeEnabled();
  await page.getByRole("button", { name: "Allow", exact: true }).click();
  expect(actions.answerAccess).toHaveBeenLastCalledWith(true);
  await page.getByRole("button", { name: "Deny", exact: true }).click();
  expect(actions.answerAccess).toHaveBeenLastCalledWith(false);
});

test("access prompt copy and accessible actions come from the catalog", async () => {
  copy.localized = true;
  render(WebExtensionAccessPrompt, { request: access });
  await expect
    .element(
      page.getByRole("heading", {
        name: "localized webext_access_prompt_title localized webext_access_prompt_extension",
      }),
    )
    .toBeVisible();
  await expect
    .element(page.getByText("localized webext_access_prompt_abilities", { exact: true }))
    .toBeVisible();
  await expect
    .element(page.getByText("localized webext_access_prompt_features", { exact: true }))
    .toBeVisible();
  for (const action of ["deny", "allow"]) {
    await expect
      .element(page.getByRole("button", { name: `localized webext_access_prompt_${action}` }))
      .toBeEnabled();
  }
});

test("a failed review can be retried without confirming the extension", async () => {
  vi.mocked(loadReview)
    .mockRejectedValueOnce(new Error("load failed"))
    .mockResolvedValueOnce(await import("../components/WebExtensionReview.svelte"));
  render(ExtensionPrompt, { review, access });
  await expect.element(page.getByRole("button", { name: "Cancel" })).toHaveFocus();
  expect(loadAccess).not.toHaveBeenCalled();
  await userEvent.keyboard("{Tab}");
  await expect.element(page.getByRole("button", { name: "Try again" })).toHaveFocus();
  await userEvent.keyboard("{Enter}");
  await expect.element(page.getByRole("button", { name: "Add", exact: true })).toBeVisible();
  expect(actions.confirm).not.toHaveBeenCalled();
  expect(actions.cancel).not.toHaveBeenCalled();
});

test("Escape cancels the review if the sheet couldn't load", async () => {
  vi.mocked(loadReview).mockRejectedValueOnce(new Error("load failed"));
  render(ExtensionPrompt, { review, access: null });
  await expect.element(page.getByRole("button", { name: "Cancel" })).toHaveFocus();
  await userEvent.keyboard("{Escape}");
  expect(actions.cancel).toHaveBeenCalledExactlyOnceWith(review.review_id);
  expect(actions.confirm).not.toHaveBeenCalled();
});

test("a failed access prompt can only deny the displayed request", async () => {
  vi.mocked(loadAccess).mockRejectedValueOnce(new Error("load failed"));
  actions.accessRequest.mockReturnValue(access);
  render(ExtensionPrompt, { review: null, access });
  const deny = page.getByRole("button", { name: "Deny" });
  await expect.element(deny).toHaveFocus();
  await expect.element(page.getByRole("button", { name: "Allow" })).not.toBeInTheDocument();
  expect(actions.answerAccess).not.toHaveBeenCalled();
  await deny.click();
  expect(actions.answerAccess.mock.calls).toEqual([[false]]);
  actions.accessRequest.mockReturnValue({ ...access, profile_id: "another-profile" });
  await userEvent.keyboard("{Escape}");
  actions.accessRequest.mockReturnValue({ ...access, request: "2" });
  await userEvent.keyboard("{Escape}");
  expect(actions.answerAccess.mock.calls).toEqual([[false]]);
});

test("a failed denial leaves its message and Deny in the fallback", async () => {
  vi.mocked(loadAccess).mockRejectedValueOnce(new Error("load failed"));
  actions.accessRequest.mockReturnValue(access);
  await render(ExtensionPrompt, { review: null, access });
  const deny = page.getByRole("button", { name: "Deny" });
  await expect.element(deny).toHaveFocus();
  await expect.element(page.getByRole("alert")).not.toBeInTheDocument();
  await userEvent.keyboard("{Enter}");
  expect(actions.answerAccess.mock.calls).toEqual([[false]]);
  answer.set({ busy: true, error: null });
  await expect.element(deny).toBeDisabled();
  await new Promise((resolve) => requestAnimationFrame(() => requestAnimationFrame(resolve)));

  answer.set({ busy: false, error: "Could not deny this request" });
  await expect.element(page.getByRole("alert")).toHaveTextContent("Could not deny this request");
  await expect.element(deny).toBeEnabled();
  await expect.element(deny).toHaveFocus();
});

test("a late review failure leaves the next access prompt alone", async () => {
  let fail!: (error: Error) => void;
  vi.mocked(loadReview).mockReturnValueOnce(new Promise((_, reject) => (fail = reject)));
  vi.mocked(loadAccess).mockResolvedValueOnce(
    await import("../components/WebExtensionAccessPrompt.svelte"),
  );
  const screen = await render(ExtensionPrompt, { review, access });
  expect(loadReview).toHaveBeenCalledOnce();
  await screen.rerender({ review: null, access });
  fail(new Error("load failed"));
  await expect.element(page.getByRole("button", { name: "Deny" })).toHaveFocus();
  await expect.element(page.getByRole("button", { name: "Try again" })).not.toBeInTheDocument();
  expect(actions.answerAccess).not.toHaveBeenCalled();
  expect(actions.cancel).not.toHaveBeenCalled();
});
