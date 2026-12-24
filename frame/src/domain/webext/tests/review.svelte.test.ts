import { beforeEach, expect, test, vi } from "vitest";
import type {
  WebExtensionAccessRequestView,
  WebExtensionReview,
  WebExtensionStoreButtonState,
  WebExtensionView,
} from "$shared/ipc/bindings";

const native = vi.hoisted(() => ({
  prepare: vi.fn(),
  confirm: vi.fn(),
  cancel: vi.fn(),
  list: vi.fn(),
  answer: vi.fn(),
  setPinned: vi.fn(),
  storeButton: vi.fn(),
  accessListen: vi.fn(),
  storeClicksListen: vi.fn(),
}));

vi.mock("$shared/ipc/bindings", async () => {
  const { mockBindings } = await import("$shared/testing/bindings");
  return mockBindings({
    webExtensionPrepare: native.prepare,
    webExtensionConfirm: native.confirm,
    webExtensionCancel: native.cancel,
    webExtensionList: native.list,
    webExtensionAnswerAccess: native.answer,
    webExtensionSetPinned: native.setPinned,
    webExtensionStoreButton: native.storeButton,
  });
});

vi.mock("$shared/ipc/native-events", () => ({
  events: {
    webExtensionAccessRequested: { listen: native.accessListen },
    webExtensionStoreClicked: { listen: native.storeClicksListen },
  },
}));

function extension(id: string, pinned: boolean): WebExtensionView {
  return {
    profile_id: "profile",
    install_id: `install-${id}`,
    id: `extension-${id}`,
    name: `Extension ${id}`,
    version: "1.0",
    description: "",
    enabled: true,
    icon: null,
    state: "running",
    error: null,
    warnings: [],
    limitations: [],
    access: "all",
    sites: [],
    site_scoped: false,
    has_options: false,
    held_update: null,
    sideloaded: false,
    pinned,
  };
}

function review(reviewId: string): WebExtensionReview {
  return {
    review_id: reviewId,
    id: "same-extension",
    name: "Fixture",
    version: "1.0",
    description: "",
    warnings: [],
    limitations: [],
    icon: null,
    update: false,
    from_file: false,
  };
}

beforeEach(() => {
  vi.resetModules();
  vi.resetAllMocks();
  native.confirm.mockResolvedValue({ status: "ok", data: null });
  native.cancel.mockResolvedValue(undefined);
  native.list.mockResolvedValue({ status: "ok", data: [] });
  native.setPinned.mockResolvedValue({ status: "ok", data: null });
  native.storeButton.mockResolvedValue(true);
  native.storeClicksListen.mockResolvedValue(() => {});
});

function storeLabel(state: WebExtensionStoreButtonState): string {
  return state === "remove"
    ? "Remove from Zephium"
    : state === "adding"
      ? "Adding…"
      : "Add to Zephium";
}

function shownStoreButton() {
  const last = native.storeButton.mock.lastCall as
    [string, string, WebExtensionStoreButtonState, string] | undefined;
  return last === undefined ? null : { state: last[2], label: last[3] };
}

test("confirmation identifies the exact displayed review", async () => {
  const webext = await import("../webext.svelte");
  native.prepare.mockResolvedValue({ status: "ok", data: review("review-a") });
  await webext.prepare("tab");
  await webext.confirm("review-a");
  expect(native.confirm).toHaveBeenCalledExactlyOnceWith("same-extension", "review-a");
});

test("a stale displayed review cannot confirm or cancel a newer review of the same extension", async () => {
  const webext = await import("../webext.svelte");
  native.prepare.mockResolvedValue({ status: "ok", data: review("review-b") });
  await webext.prepare("tab");
  await webext.confirm("review-a");
  webext.cancel("review-a");
  expect(native.confirm).not.toHaveBeenCalled();
  expect(native.cancel).not.toHaveBeenCalled();
  expect(webext.review()?.review_id).toBe("review-b");
});

test("an earlier confirmation cannot discard a newer review when it settles", async () => {
  const webext = await import("../webext.svelte");
  native.prepare.mockResolvedValueOnce({ status: "ok", data: review("review-a") });
  await webext.prepare("tab");
  let complete!: (value: { status: "ok"; data: null }) => void;
  native.confirm.mockReturnValueOnce(new Promise((resolve) => (complete = resolve)));
  const confirming = webext.confirm("review-a");
  native.prepare.mockResolvedValueOnce({ status: "ok", data: review("review-b") });
  await webext.prepare("tab");
  complete({ status: "ok", data: null });
  await confirming;
  expect(webext.review()?.review_id).toBe("review-b");
});

test("cancellation identifies the exact current review", async () => {
  const webext = await import("../webext.svelte");
  native.prepare.mockResolvedValueOnce({ status: "ok", data: review("review-a") });
  await webext.prepare("tab");
  webext.cancel("review-a");
  expect(native.cancel).toHaveBeenCalledExactlyOnceWith("review-a");
  expect(webext.review()).toBeNull();
});

test("a newly prepared review clears errors from the replaced review", async () => {
  const webext = await import("../webext.svelte");
  native.prepare.mockResolvedValueOnce({ status: "ok", data: review("review-a") });
  await webext.prepare("tab");
  let prepared!: (value: unknown) => void;
  native.prepare.mockReturnValueOnce(new Promise((resolve) => (prepared = resolve)));
  const preparing = webext.prepare("another-tab");
  native.confirm.mockResolvedValueOnce({ status: "error", error: "The old review changed." });
  await webext.confirm("review-a");
  expect(webext.error()).toBe("The old review changed.");
  prepared({ status: "ok", data: review("review-b") });
  await preparing;
  expect(webext.review()?.review_id).toBe("review-b");
  expect(webext.error()).toBeNull();
});

test.each(["result", "rejection"])(
  "a failed access answer (%s) keeps the prompt for retry or denial",
  async (failure) => {
    const webext = await import("../webext.svelte");
    let receive!: (event: { payload: WebExtensionAccessRequestView }) => void;
    native.accessListen.mockImplementation((listener) => {
      receive = listener;
      return Promise.resolve(() => {});
    });
    await webext.listenForAccess();
    const first: WebExtensionAccessRequestView = {
      profile_id: "profile",
      request: "1",
      extension_id: "extension",
      warnings: [],
      permissions: ["bookmarks"],
      patterns: [],
    };
    const second = { ...first, request: "2" };
    receive({ payload: first });
    receive({ payload: second });
    if (failure === "result")
      native.answer.mockResolvedValueOnce({ status: "error", error: "Could not save access." });
    else native.answer.mockRejectedValueOnce("Could not save access.");
    await webext.answerAccess(true);
    expect(webext.accessRequest()).toEqual(first);
    expect(webext.accessError()).toBe("Could not save access.");
    expect(webext.isAnswering()).toBe(false);
    native.answer.mockResolvedValueOnce({ status: "ok", data: null });
    await webext.answerAccess(false);
    expect(native.answer).toHaveBeenLastCalledWith(first, false);
    expect(webext.accessRequest()).toEqual(second);
    expect(webext.accessError()).toBeNull();
  },
);

test("access approval can be retried after a failed save", async () => {
  const webext = await import("../webext.svelte");
  const request: WebExtensionAccessRequestView = {
    profile_id: "profile",
    request: "1",
    extension_id: "extension",
    warnings: [],
    permissions: [],
    patterns: [],
  };
  native.accessListen.mockImplementation((listener) => {
    listener({ payload: request });
    return Promise.resolve(() => {});
  });
  await webext.listenForAccess();
  native.answer.mockResolvedValueOnce({ status: "error", error: "Could not save access." });
  await webext.answerAccess(true);
  native.answer.mockResolvedValueOnce({ status: "ok", data: null });
  await webext.answerAccess(true);
  expect(native.answer).toHaveBeenCalledTimes(2);
  expect(native.answer).toHaveBeenLastCalledWith(request, true);
  expect(webext.accessRequest()).toBeNull();
  expect(webext.accessError()).toBeNull();
});

test("a fourth enabled extension can be pinned and native is notified", async () => {
  const webext = await import("../webext.svelte");
  native.list.mockResolvedValueOnce({
    status: "ok",
    data: [extension("a", true), extension("b", true), extension("c", true), extension("d", false)],
  });
  await webext.refresh();

  await webext.setPinned("extension-d", true);

  expect(
    webext
      .list()
      .filter((item) => item.pinned)
      .map((item) => item.id),
  ).toEqual(["extension-a", "extension-b", "extension-c", "extension-d"]);
  expect(native.setPinned).toHaveBeenCalledExactlyOnceWith("extension-d", true);
});

test("the store button stays adding from prepare through review, confirming and settling until the extension runs", async () => {
  const webext = await import("../webext.svelte");
  webext.showStoreButton("tab", "same-extension", storeLabel);
  expect(shownStoreButton()).toEqual({ state: "add", label: "Add to Zephium" });

  let finishPrepare!: (value: { status: "ok"; data: WebExtensionReview }) => void;
  native.prepare.mockReturnValueOnce(new Promise((resolve) => (finishPrepare = resolve)));
  const preparing = webext.prepare("tab");
  expect(webext.isInstalling()).toBe(true);
  webext.showStoreButton("tab", "same-extension", storeLabel);
  expect(shownStoreButton()).toEqual({ state: "adding", label: "Adding…" });

  finishPrepare({ status: "ok", data: review("review-a") });
  await preparing;
  expect(webext.review()?.review_id).toBe("review-a");
  expect(webext.isInstalling()).toBe(true);
  webext.showStoreButton("tab", "same-extension", storeLabel);
  expect(shownStoreButton()).toEqual({ state: "adding", label: "Adding…" });

  let finishConfirm!: (value: { status: "ok"; data: null }) => void;
  native.confirm.mockReturnValueOnce(new Promise((resolve) => (finishConfirm = resolve)));
  let finishList!: (value: { status: "ok"; data: WebExtensionView[] }) => void;
  native.list.mockReturnValueOnce(new Promise((resolve) => (finishList = resolve)));
  const confirming = webext.confirm("review-a");
  expect(webext.isConfirming()).toBe(true);
  expect(webext.isInstalling()).toBe(true);
  webext.showStoreButton("tab", "same-extension", storeLabel);
  expect(shownStoreButton()).toEqual({ state: "adding", label: "Adding…" });

  finishConfirm({ status: "ok", data: null });
  await vi.waitFor(() => expect(webext.review()).toBeNull());
  // Between confirmation and the list read the extension is still settling.
  expect(webext.isInstalling()).toBe(true);
  webext.showStoreButton("tab", "same-extension", storeLabel);
  expect(shownStoreButton()).toEqual({ state: "adding", label: "Adding…" });

  finishList({
    status: "ok",
    data: [{ ...extension("x", false), id: "same-extension", install_id: "install-1" }],
  });
  await confirming;
  expect(webext.isInstalling()).toBe(false);
  webext.showStoreButton("tab", "same-extension", storeLabel);
  expect(shownStoreButton()).toEqual({ state: "remove", label: "Remove from Zephium" });
});

test("a second prepare or store click cannot start a duplicate download while reviewing", async () => {
  const webext = await import("../webext.svelte");
  let finishPrepare!: (value: { status: "ok"; data: WebExtensionReview }) => void;
  native.prepare.mockReturnValueOnce(new Promise((resolve) => (finishPrepare = resolve)));
  let receive!: (event: { payload: { tab_id: string; extension_id: string } }) => void;
  native.storeClicksListen.mockImplementation((listener) => {
    receive = listener;
    return Promise.resolve(() => {});
  });
  await webext.listenForStoreClicks();

  const first = webext.prepare("tab");
  receive({ payload: { tab_id: "tab", extension_id: "same-extension" } });
  expect(native.prepare).toHaveBeenCalledTimes(1);

  finishPrepare({ status: "ok", data: review("review-a") });
  await first;
  await webext.prepare("tab");
  receive({ payload: { tab_id: "tab", extension_id: "same-extension" } });
  expect(native.prepare).toHaveBeenCalledTimes(1);
  expect(webext.review()?.review_id).toBe("review-a");
});

test("cancelling a review returns the store button to add", async () => {
  const webext = await import("../webext.svelte");
  native.prepare.mockResolvedValueOnce({ status: "ok", data: review("review-a") });
  await webext.prepare("tab");
  webext.showStoreButton("tab", "same-extension", storeLabel);
  expect(shownStoreButton()?.state).toBe("adding");

  webext.cancel("review-a");
  expect(webext.review()).toBeNull();
  expect(webext.isInstalling()).toBe(false);
  webext.showStoreButton("tab", "same-extension", storeLabel);
  expect(shownStoreButton()).toEqual({ state: "add", label: "Add to Zephium" });
});

test.each(["result", "rejection"])(
  "a failed prepare (%s) clears the pending state and returns the button to add",
  async (failure) => {
    const webext = await import("../webext.svelte");
    if (failure === "result")
      native.prepare.mockResolvedValueOnce({ status: "error", error: "Could not download." });
    else native.prepare.mockRejectedValueOnce(new Error("Network down."));

    await webext.prepare("tab");
    expect(webext.error()).toBe(failure === "result" ? "Could not download." : "Network down.");
    expect(webext.review()).toBeNull();
    expect(webext.isInstalling()).toBe(false);
    webext.showStoreButton("tab", "same-extension", storeLabel);
    expect(shownStoreButton()).toEqual({ state: "add", label: "Add to Zephium" });
  },
);

test("a failed confirmation keeps the review open and the button adding", async () => {
  const webext = await import("../webext.svelte");
  native.prepare.mockResolvedValueOnce({ status: "ok", data: review("review-a") });
  await webext.prepare("tab");
  native.confirm.mockResolvedValueOnce({ status: "error", error: "Could not install." });
  await webext.confirm("review-a");
  expect(webext.review()?.review_id).toBe("review-a");
  expect(webext.error()).toBe("Could not install.");
  expect(webext.isInstalling()).toBe(true);
  webext.showStoreButton("tab", "same-extension", storeLabel);
  expect(shownStoreButton()).toEqual({ state: "adding", label: "Adding…" });
});
