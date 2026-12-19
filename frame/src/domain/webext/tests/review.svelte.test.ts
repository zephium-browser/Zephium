import { beforeEach, expect, test, vi } from "vitest";
import type {
  WebExtensionAccessRequestView,
  WebExtensionReview,
  WebExtensionView,
} from "$shared/ipc/bindings";

const native = vi.hoisted(() => ({
  prepare: vi.fn(),
  confirm: vi.fn(),
  cancel: vi.fn(),
  list: vi.fn(),
  answer: vi.fn(),
  setPinned: vi.fn(),
  accessListen: vi.fn(),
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
  });
});

vi.mock("$shared/ipc/native-events", () => ({
  events: { webExtensionAccessRequested: { listen: native.accessListen } },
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
});

test("a prepared review is retired when the profile changes", async () => {
  const webext = await import("../webext.svelte");
  await webext.refreshProfile("first");
  native.prepare.mockResolvedValueOnce({ status: "ok", data: review("old") });
  await webext.prepare("tab");
  await webext.refreshProfile("other");
  expect(webext.review()).toBeNull();
  expect(native.cancel).toHaveBeenCalledExactlyOnceWith("old");
  await webext.confirm("old");
  expect(native.confirm).not.toHaveBeenCalled();
});

test("a late preparation cannot open its sheet after switching away and back", async () => {
  const webext = await import("../webext.svelte");
  await webext.refreshProfile("first");
  let finish!: () => void;
  native.prepare.mockReturnValueOnce(
    new Promise((resolve) => {
      finish = () => resolve({ status: "ok", data: review("late") });
    }),
  );
  const pending = webext.prepare("tab");
  await webext.refreshProfile("other");
  await webext.refreshProfile("first");
  native.cancel.mockRejectedValueOnce(new Error("offline"));
  finish();
  await pending;
  expect(webext.review()).toBeNull();
  expect(webext.isInstalling()).toBe(false);
  expect(native.cancel).toHaveBeenCalledExactlyOnceWith("late");
  expect(webext.error()).toBeNull();
});

test("a late confirmation cannot mark the next profile as installing", async () => {
  const webext = await import("../webext.svelte");
  await webext.refreshProfile("first");
  native.prepare.mockResolvedValueOnce({ status: "ok", data: review("old") });
  await webext.prepare("tab");
  let finish!: () => void;
  native.confirm.mockReturnValueOnce(
    new Promise((resolve) => {
      finish = () => resolve({ status: "ok", data: null });
    }),
  );
  const pending = webext.confirm("old");
  await webext.refreshProfile("other");
  native.list.mockRejectedValueOnce(new Error("offline"));
  finish();
  await pending;
  expect(native.cancel).not.toHaveBeenCalled();
  expect(webext.review()).toBeNull();
  expect(webext.isInstalling()).toBe(false);
  expect(webext.error()).toBeNull();
  expect(webext.listFailed()).toBe(false);
});

test("a rejected review releases preparation and allows a second attempt", async () => {
  const webext = await import("../webext.svelte");
  native.prepare
    .mockRejectedValueOnce(new Error("lost file path"))
    .mockResolvedValueOnce({ status: "ok", data: review("review-b") });
  await webext.prepare("tab");
  expect(webext.isInstalling()).toBe(false);
  expect(webext.review()).toBeNull();
  expect(webext.error()).toBeTruthy();
  expect(webext.error()).not.toContain("lost file path");
  await webext.prepare("tab");
  expect(webext.review()?.review_id).toBe("review-b");
  expect(webext.error()).toBeNull();
});

test("a lost confirmation leaves this review dismissible without replaying it", async () => {
  const webext = await import("../webext.svelte");
  native.prepare.mockResolvedValueOnce({ status: "ok", data: review("review-a") });
  await webext.prepare("tab");
  native.confirm.mockRejectedValueOnce(new Error("transport"));
  await webext.confirm("review-a");
  expect(webext.review()?.review_id).toBe("review-a");
  expect(webext.isInstalling()).toBe(false);
  expect(webext.error()).toBeTruthy();
  expect(webext.error()).not.toContain("transport");
  expect(native.confirm).toHaveBeenCalledTimes(1);
  webext.cancel("review-a");
  expect(native.cancel).toHaveBeenCalledExactlyOnceWith("review-a");
});

test("an older confirmation rejection does not put an error on the new review", async () => {
  const webext = await import("../webext.svelte");
  native.prepare
    .mockResolvedValueOnce({ status: "ok", data: review("review-a") })
    .mockResolvedValueOnce({ status: "ok", data: review("review-b") });
  await webext.prepare("tab");
  let reject!: (reason: Error) => void;
  native.confirm.mockReturnValueOnce(new Promise((_, fail) => (reject = fail)));
  const old = webext.confirm("review-a");
  await webext.prepare("other");
  reject(new Error("old"));
  await old;
  expect(webext.review()?.review_id).toBe("review-b");
  expect(webext.error()).toBeNull();
  expect(webext.isConfirming()).toBe(false);
});

test("switching profiles cancels the follow-up to an incomplete installation list", async () => {
  const webext = await import("../webext.svelte");
  vi.useFakeTimers();
  try {
    await webext.refreshProfile("first");
    native.prepare.mockResolvedValueOnce({ status: "ok", data: review("review-a") });
    native.list.mockResolvedValueOnce({ status: "ok", data: [null] });
    await webext.prepare("tab");
    await webext.confirm("review-a");
    expect(webext.isInstalling()).toBe(true);
    await webext.refreshProfile("other");
    expect(webext.isInstalling()).toBe(false);
    await vi.advanceTimersByTimeAsync(3000);
    expect(native.list).toHaveBeenCalledTimes(3);
    expect(native.confirm).toHaveBeenCalledOnce();
    expect(webext.error()).toBeNull();
    expect(webext.listFailed()).toBe(false);
  } finally {
    vi.useRealTimers();
  }
});

test("a lost list reply after confirmation does not keep the store in Adding", async () => {
  const webext = await import("../webext.svelte");
  native.prepare.mockResolvedValueOnce({ status: "ok", data: review("review-a") });
  await webext.prepare("tab");
  native.list.mockRejectedValueOnce(new Error("transport"));
  await webext.confirm("review-a");
  expect(webext.isInstalling()).toBe(false);
  expect(webext.review()).toBeNull();
  expect(native.confirm).toHaveBeenCalledTimes(1);
  expect(webext.error()).toBeTruthy();
  await webext.refresh();
  expect(webext.isAvailable()).toBe(true);
  expect(webext.error()).toBeNull();
});

test("an older list rejection cannot fail a more recent successful read", async () => {
  const webext = await import("../webext.svelte");
  native.prepare.mockResolvedValueOnce({ status: "ok", data: review("review-a") });
  await webext.prepare("tab");
  let reject!: (reason: Error) => void;
  let listed!: () => void;
  const reading = new Promise<void>((resolve) => (listed = resolve));
  native.list.mockImplementationOnce(
    () =>
      new Promise((_, fail) => {
        reject = fail;
        listed();
      }),
  );
  const old = webext.confirm("review-a");
  await reading;
  await webext.refresh();
  reject(new Error("lost earlier list"));
  await old;
  expect(webext.isInstalling()).toBe(false);
  expect(webext.isAvailable()).toBe(true);
  expect(webext.error()).toBeNull();
});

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
