import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { render } from "vitest-browser-svelte";
import { page, userEvent } from "vitest/browser";
import "$styles/global.css";
import BrowserApp from "../BrowserApp.svelte";
import {
  promptPreferences,
  promptState,
  resetPromptState,
} from "$shared/testing/prompt-state.svelte";

const native = vi.hoisted(() => ({
  chromeModal: vi.fn(async (_open: boolean) => {}),
}));
const actions = vi.hoisted(() => ({
  confirm: vi.fn(async (_reviewId: string) => {}),
  cancel: vi.fn(),
  answerAccess: vi.fn(async (_allowed: boolean) => {}),
}));

vi.mock("$shared/ipc/bindings", async () => {
  const { mockBindings } = await import("$shared/testing/bindings");
  return mockBindings({
    chromeModal: native.chromeModal,
    uiReady: async () => true,
  });
});

vi.mock("$shared/platform", async (original) => ({
  ...(await original<Record<string, unknown>>()),
  IS_MAC: true,
  IS_WINDOWS: false,
}));
vi.mock("$shared/lib/close", () => ({ installCloseService: () => {} }));
vi.mock("$shared/lib/accelerator", () => ({ acceleratorFrom: () => null }));
vi.mock("$shared/lib/locale.svelte", () => ({ applyLanguage: async () => {} }));
vi.mock("$session/motion.svelte", () => ({ reveal: () => {}, dispose: () => {} }));
vi.mock("$session/tools.svelte", () => ({ init: async () => {}, dispose: () => {} }));
vi.mock("$session/sidebar-mode.svelte", () => ({
  COMPACT_WIDTH: 48,
  effectiveWidth: () => 320,
  expandBriefly: () => () => {},
  hasPanel: () => false,
  adoptMode: () => {},
  init: async () => {},
  dispose: () => {},
}));

vi.mock("$domain/webext", async () => {
  const { promptState } = await import("$shared/testing/prompt-state.svelte");
  return {
    webext: {
      review: () => promptState.review,
      accessRequest: () => promptState.access,
      isConfirming: () => promptState.confirming,
      isAnswering: () => promptState.answering,
      error: () => promptState.error,
      accessError: () => promptState.accessError,
      named: () => null,
      isAvailable: () => false,
      isInstalling: () => false,
      refresh: async () => {},
      listenForAccess: async () => () => {},
      listenForStoreClicks: async () => () => {},
      listenForDrops: async () => () => {},
      showStoreButton: () => {},
      confirm: async (reviewId: string) => {
        await actions.confirm(reviewId);
        if (promptState.review?.review_id === reviewId) promptState.review = null;
      },
      cancel: (reviewId: string) => {
        actions.cancel(reviewId);
        if (promptState.review?.review_id === reviewId) promptState.review = null;
      },
      answerAccess: async (allowed: boolean) => {
        await actions.answerAccess(allowed);
        promptState.access = null;
      },
    },
  };
});
vi.mock("$domain/preferences", async () => {
  const { promptPreferences } = await import("$shared/testing/prompt-state.svelte");
  return {
    preferences: {
      value: (key: string) => (key === "ui.tab-layout" ? promptPreferences.layout : ""),
      init: async () => {},
      dispose: () => {},
    },
  };
});
vi.mock("$domain/surface", async () => {
  const { holdChromeModal } = await vi.importActual<{
    holdChromeModal: () => () => void;
  }>("$domain/surface/chrome-modal");
  return {
    holdChromeModal,
    surface: { init: async () => {}, dispose: () => {}, currentPage: () => null },
  };
});
vi.mock("$domain/blocker", () => ({ blocker: { init: async () => {}, dispose: () => {} } }));
vi.mock("$domain/extensions", () => ({
  extensions: { init: async () => {}, dispose: () => {}, chromeStoreListingId: () => null },
}));
vi.mock("$domain/favicons", () => ({ favicons: { init: async () => {}, dispose: () => {} } }));
vi.mock("$domain/layout", () => ({ layout: { init: async () => {}, dispose: () => {} } }));
vi.mock("$domain/operations", () => ({ operations: { init: async () => {}, dispose: () => {} } }));
vi.mock("$domain/permissions", () => ({
  pagePermissions: { prompt: () => null, init: async () => {}, dispose: () => {} },
}));
vi.mock("$domain/runtime", () => ({ runtime: { init: async () => {}, dispose: () => {} } }));
vi.mock("$domain/media-player", () => ({
  mediaPlayer: { init: async () => {}, dispose: () => {} },
}));
vi.mock("$domain/updates", () => ({ updates: { init: async () => {}, dispose: () => {} } }));
vi.mock("$domain/time", () => ({ focus: { init: async () => {}, dispose: () => {} } }));
vi.mock("$domain/tabs", () => ({
  tabs: {
    activeSpace: () => null,
    activeSpaceId: () => null,
    activeTab: () => null,
    profile: () => null,
    init: async () => {},
    dispose: () => {},
  },
}));
vi.mock("$domain/appearance", () => ({
  theme: {
    init: async () => {},
    dispose: () => {},
    applyUiPreferences: () => {},
    applyCustomization: () => {},
    applyLayout: () => {},
  },
}));
vi.mock("$domain/ui-commands", () => ({
  uiCommands: { init: async () => {}, dispose: () => {} },
}));
vi.mock("$domain/keymap", () => ({
  keymap: { init: async () => {}, dispose: () => {}, commandFor: () => null },
}));
vi.mock("$domain/browser-import", () => ({
  browserImport: { available: () => true, provide: () => {} },
  nativeImportAdapter: () => ({}),
}));
vi.mock("$features/address", () => ({ findInPage: { dispose: () => {} } }));
vi.mock("$features/tabs", () => ({
  applySpaceTheme: () => {},
  spaceThemeValues: () => ({ theme: "", custom: "" }),
}));
vi.mock("$features/updates", () => ({
  updateNotices: { init: async () => {}, dispose: () => {} },
}));
vi.mock("$features/permissions", async () => ({
  PagePermissionPrompt: (await import("./StageStub.svelte")).default,
}));
vi.mock("$features/split", async () => ({
  Dividers: (await import("./StageStub.svelte")).default,
}));
vi.mock("../Shell.svelte", async () => ({
  default: (await import("./StageStub.svelte")).default,
}));

const review = {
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
const accessRequest = {
  profile_id: "profile",
  request: "1",
  extension_id: "extension",
  warnings: [],
  permissions: [],
  patterns: [],
};

const settle = () => new Promise((done) => setTimeout(done, 20));
const contents = () => document.querySelector<HTMLElement>(".contents")!;

beforeEach(async () => {
  resetPromptState();
  await settle();
  vi.clearAllMocks();
});

afterEach(() => {
  resetPromptState();
});

test("top bar review holds the chrome modal and releases it when cancelled", async () => {
  await page.viewport(1280, 800);
  promptPreferences.layout = "horizontal";
  promptState.review = review;
  const screen = await render(BrowserApp);
  await expect.poll(() => native.chromeModal.mock.calls).toEqual([[true]]);
  expect(contents().inert).toBe(true);
  const dialog = screen.getByRole("alertdialog");
  await expect.element(dialog).toBeVisible();
  expect(dialog.element().classList.contains("modal")).toBe(true);

  await screen.getByRole("button", { name: "Cancel", exact: true }).click();
  expect(actions.cancel).toHaveBeenCalledExactlyOnceWith("displayed-review");
  await expect.poll(() => native.chromeModal.mock.calls).toEqual([[true], [false]]);
  expect(contents().inert).toBe(false);
  expect(document.querySelector(".prompt-sheet")).toBeNull();
});

test("top bar review releases the chrome modal when confirmed", async () => {
  await page.viewport(1280, 800);
  promptPreferences.layout = "horizontal";
  promptState.review = review;
  const screen = await render(BrowserApp);
  await expect.poll(() => native.chromeModal.mock.calls).toEqual([[true]]);
  await screen.getByRole("button", { name: "Add", exact: true }).click();
  expect(actions.confirm).toHaveBeenCalledExactlyOnceWith("displayed-review");
  await expect.poll(() => native.chromeModal.mock.calls).toEqual([[true], [false]]);
  expect(contents().inert).toBe(false);
});

test("top bar access prompt holds the chrome modal and Escape releases it", async () => {
  await page.viewport(1280, 800);
  promptPreferences.layout = "horizontal";
  promptState.access = accessRequest;
  const screen = await render(BrowserApp);
  await expect.poll(() => native.chromeModal.mock.calls).toEqual([[true]]);
  expect(contents().inert).toBe(true);
  await expect.element(screen.getByRole("alertdialog")).toBeVisible();
  await expect
    .poll(() => document.querySelector(".prompt-sheet")?.classList.contains("modal"))
    .toBe(true);

  await page.getByRole("button", { name: "Deny", exact: true }).click();
  expect(actions.answerAccess).toHaveBeenCalledExactlyOnceWith(false);
  await expect.poll(() => native.chromeModal.mock.calls).toEqual([[true], [false]]);
  expect(contents().inert).toBe(false);
});

test("replacing a review with an access prompt keeps the chrome modal held", async () => {
  await page.viewport(1280, 800);
  promptPreferences.layout = "horizontal";
  promptState.review = review;
  const screen = await render(BrowserApp);
  await expect.poll(() => native.chromeModal.mock.calls).toEqual([[true]]);

  promptState.review = null;
  promptState.access = accessRequest;
  await expect.element(screen.getByRole("button", { name: "Allow", exact: true })).toBeVisible();
  await settle();
  expect(native.chromeModal.mock.calls).toEqual([[true]]);
  expect(contents().inert).toBe(true);

  await userEvent.keyboard("{Escape}");
  expect(actions.answerAccess).toHaveBeenCalledExactlyOnceWith(false);
  await expect.poll(() => native.chromeModal.mock.calls).toEqual([[true], [false]]);
  expect(contents().inert).toBe(false);
});

test("left sidebar prompts never hold the chrome modal; live switches do", async () => {
  await page.viewport(1280, 800);
  promptPreferences.layout = "vertical";
  promptState.review = review;
  const screen = await render(BrowserApp);
  await expect.element(screen.getByRole("alertdialog")).toBeVisible();
  expect(document.querySelector(".prompt-sheet")?.classList.contains("sidebar-sheet")).toBe(true);
  await settle();
  expect(native.chromeModal).not.toHaveBeenCalled();
  expect(contents().inert).toBe(true);

  promptPreferences.layout = "horizontal";
  await expect.poll(() => native.chromeModal.mock.calls).toEqual([[true]]);
  await expect
    .poll(() => document.querySelector(".prompt-sheet")?.classList.contains("modal"))
    .toBe(true);
  expect(contents().inert).toBe(true);

  promptPreferences.layout = "vertical";
  await expect.poll(() => native.chromeModal.mock.calls).toEqual([[true], [false]]);
  await expect
    .poll(() => document.querySelector(".prompt-sheet")?.classList.contains("sidebar-sheet"))
    .toBe(true);
  expect(contents().inert).toBe(true);

  await screen.getByRole("button", { name: "Cancel", exact: true }).click();
  expect(contents().inert).toBe(false);
  await settle();
  expect(native.chromeModal.mock.calls).toEqual([[true], [false]]);
});
