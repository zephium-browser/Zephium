import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { render } from "vitest-browser-svelte";
import { page, userEvent } from "vitest/browser";
import type { WebExtensionReview as Review } from "$shared/ipc/bindings";
import "$styles/global.css";
import WebExtensionAccessPrompt from "../components/WebExtensionAccessPrompt.svelte";
import WebExtensionReview from "../components/WebExtensionReview.svelte";
import {
  promptPreferences,
  promptState,
  resetPromptState,
} from "$shared/testing/prompt-state.svelte";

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

const actions = vi.hoisted(() => ({
  confirm: vi.fn(async () => {}),
  cancel: vi.fn(),
  answerAccess: vi.fn(async () => {}),
}));
const sidebar = vi.hoisted(() => ({ expands: 0, releases: 0 }));

vi.mock("$domain/webext", async () => {
  const { promptState } = await import("$shared/testing/prompt-state.svelte");
  return {
    webext: {
      ...actions,
      review: () => promptState.review,
      accessRequest: () => promptState.access,
      isConfirming: () => promptState.confirming,
      error: () => promptState.error,
      isAnswering: () => promptState.answering,
      accessError: () => promptState.accessError,
      named: () => null,
    },
  };
});
vi.mock("$domain/preferences", async () => {
  const { promptPreferences } = await import("$shared/testing/prompt-state.svelte");
  return {
    preferences: {
      value: (key: string) => (key === "ui.tab-layout" ? promptPreferences.layout : ""),
    },
  };
});
vi.mock("$session/sidebar-mode.svelte", () => ({
  COMPACT_WIDTH: 48,
  effectiveWidth: () => 320,
  expandBriefly: () => {
    sidebar.expands += 1;
    return () => {
      sidebar.releases += 1;
    };
  },
  hasPanel: () => false,
}));

// Runs after the browser renderer's own beforeEach cleanup has unmounted the
// previous test's prompt, so resetting layout cannot trigger its effect.
beforeEach(() => {
  vi.clearAllMocks();
  resetPromptState();
  sidebar.expands = 0;
  sidebar.releases = 0;
  copy.localized = false;
});

afterEach(() => {
  vi.clearAllMocks();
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
  promptState.accessError = "Could not save access.";
  render(WebExtensionAccessPrompt, {
    request: {
      profile_id: "profile",
      request: "1",
      extension_id: "extension",
      warnings: [],
      permissions: [],
      patterns: [],
    },
  });
  await expect.element(page.getByRole("alert")).toHaveTextContent("Could not save access.");
  await expect.element(page.getByRole("button", { name: "Deny", exact: true })).toBeEnabled();
  await page.getByRole("button", { name: "Allow", exact: true }).click();
  expect(actions.answerAccess).toHaveBeenLastCalledWith(true);
  await page.getByRole("button", { name: "Deny", exact: true }).click();
  expect(actions.answerAccess).toHaveBeenLastCalledWith(false);
});

test("access prompt copy and accessible actions come from the catalog", async () => {
  copy.localized = true;
  render(WebExtensionAccessPrompt, {
    request: {
      profile_id: "profile",
      request: "1",
      extension_id: "extension",
      warnings: [],
      permissions: [],
      patterns: [],
    },
  });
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

const accessRequest = {
  profile_id: "profile",
  request: "1",
  extension_id: "extension",
  warnings: [],
  permissions: [],
  patterns: [],
};

test("top bar shows the review as a centered modal over a backdrop, focused inside", async () => {
  promptPreferences.layout = "horizontal";
  await page.viewport(1280, 800);
  const screen = await render(WebExtensionReview, { review });
  const dialog = screen.getByRole("alertdialog");
  await expect.element(dialog).toBeVisible();
  const card = dialog.element() as HTMLElement;
  // The entrance animation starts slightly scaled; wait for it to settle.
  await expect.poll(() => Math.round(card.getBoundingClientRect().width)).toBe(360);
  const rect = card.getBoundingClientRect();
  expect(card.classList.contains("modal")).toBe(true);
  expect(card.classList.contains("sidebar-sheet")).toBe(false);
  expect(card.style.left).toBe("");
  expect(Math.abs(rect.left + rect.width / 2 - window.innerWidth / 2)).toBeLessThanOrEqual(1);
  expect(Math.abs(rect.top + rect.height / 2 - window.innerHeight / 2)).toBeLessThanOrEqual(1);
  expect(rect.width).toBeCloseTo(360, 0);
  expect(rect.left).toBeGreaterThan(8);
  expect(screen.container.querySelector(".prompt-backdrop")).not.toBeNull();
  expect(sidebar.expands).toBe(0);
  await expect.poll(() => card.contains(document.activeElement)).toBe(true);
  expect(document.activeElement).toBe(
    page.getByRole("button", { name: "Cancel", exact: true }).element(),
  );
});

test("top bar keeps the actions reachable by scrolling inside a short card", async () => {
  promptPreferences.layout = "horizontal";
  await page.viewport(360, 220);
  const screen = await render(WebExtensionReview, {
    review: {
      ...review,
      warnings: ["Read your data on every site", "Change your settings"],
      limitations: ["Can't show its side panel", "Can't add a toolbar button"],
    },
  });
  await screen.getByRole("button", { name: "Some features may not work in Zephium" }).click();
  const card = screen.getByRole("alertdialog").element() as HTMLElement;
  const rect = card.getBoundingClientRect();
  expect(rect.left).toBeGreaterThanOrEqual(0);
  expect(rect.right).toBeLessThanOrEqual(window.innerWidth);
  expect(rect.top).toBeGreaterThanOrEqual(0);
  expect(rect.bottom).toBeLessThanOrEqual(window.innerHeight);
  expect(rect.width).toBeLessThanOrEqual(window.innerWidth - 32);
  expect(card.scrollHeight).toBeGreaterThan(card.clientHeight);
  card.scrollTop = card.scrollHeight;
  const add = page.getByRole("button", { name: "Add", exact: true }).element();
  const addRect = add.getBoundingClientRect();
  expect(addRect.top).toBeGreaterThanOrEqual(rect.top - 1);
  expect(addRect.bottom).toBeLessThanOrEqual(rect.bottom + 1);
  await userEvent.click(add);
  expect(actions.confirm).toHaveBeenCalledExactlyOnceWith("displayed-review");
});

test("top bar shows the access prompt as a centered modal, focused inside", async () => {
  promptPreferences.layout = "horizontal";
  await page.viewport(1280, 800);
  const screen = await render(WebExtensionAccessPrompt, { request: accessRequest });
  const dialog = screen.getByRole("alertdialog");
  await expect.element(dialog).toBeVisible();
  const card = dialog.element() as HTMLElement;
  const rect = card.getBoundingClientRect();
  expect(card.classList.contains("modal")).toBe(true);
  expect(Math.abs(rect.left + rect.width / 2 - window.innerWidth / 2)).toBeLessThanOrEqual(1);
  expect(screen.container.querySelector(".prompt-backdrop")).not.toBeNull();
  expect(sidebar.expands).toBe(0);
  await expect.poll(() => card.contains(document.activeElement)).toBe(true);
  expect(document.activeElement).toBe(
    page.getByRole("button", { name: "Deny", exact: true }).element(),
  );
  await userEvent.keyboard("{Escape}");
  expect(actions.answerAccess).toHaveBeenCalledExactlyOnceWith(false);
});

test("left sidebar keeps the sheet in the column and expands it briefly", async () => {
  promptPreferences.layout = "vertical";
  await page.viewport(1280, 800);
  const screen = await render(WebExtensionReview, { review });
  const card = screen.getByRole("alertdialog").element() as HTMLElement;
  await expect.element(page.getByRole("alertdialog")).toBeVisible();
  expect(card.classList.contains("sidebar-sheet")).toBe(true);
  expect(card.classList.contains("modal")).toBe(false);
  expect(card.style.left).toBe("8px");
  expect(card.style.width).toBe("304px");
  expect(screen.container.querySelector(".prompt-backdrop")).toBeNull();
  expect(sidebar.expands).toBe(1);
  await expect.poll(() => card.contains(document.activeElement)).toBe(true);
  await screen.unmount();
  expect(sidebar.releases).toBe(1);
});

test("switching layout live moves the open prompt between sidebar sheet and centered modal", async () => {
  promptPreferences.layout = "vertical";
  await page.viewport(1280, 800);
  const screen = await render(WebExtensionReview, { review });
  expect(screen.container.querySelector(".prompt-sheet")?.classList.contains("sidebar-sheet")).toBe(
    true,
  );
  promptPreferences.layout = "horizontal";
  await expect
    .poll(() => screen.container.querySelector(".prompt-sheet")?.classList.contains("modal"))
    .toBe(true);
  expect(sidebar.releases).toBe(1);
  expect(screen.container.querySelector(".prompt-backdrop")).not.toBeNull();
  await expect
    .poll(() =>
      (screen.container.querySelector(".prompt-sheet") as HTMLElement).contains(
        document.activeElement,
      ),
    )
    .toBe(true);
  promptPreferences.layout = "vertical";
  await expect
    .poll(() =>
      screen.container.querySelector(".prompt-sheet")?.classList.contains("sidebar-sheet"),
    )
    .toBe(true);
  expect(sidebar.expands).toBe(2);
  expect(screen.container.querySelector(".prompt-backdrop")).toBeNull();
  await expect
    .poll(() =>
      (screen.container.querySelector(".prompt-sheet") as HTMLElement).contains(
        document.activeElement,
      ),
    )
    .toBe(true);
});
