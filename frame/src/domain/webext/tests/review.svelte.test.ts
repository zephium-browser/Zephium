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

async function unpinned() {
  const webext = await import("../webext.svelte");
  const row = extension("a", false);
  native.list.mockResolvedValue({ status: "ok", data: [row] });
  await webext.refresh();
  return { webext, row };
}

test("pinning waits for the registry, ignores a second click and allows retry", async () => {
  const { webext, row } = await unpinned();
  let refuse!: (result: { status: "error"; error: string }) => void;
  native.setPinned.mockReturnValueOnce(new Promise((resolve) => (refuse = resolve)));
  const first = webext.setPinned(row.id, true);
  expect(webext.named(row.id)?.pinned).toBe(false);
  expect(webext.isPinning(row)).toBe(true);
  await webext.setPinned(row.id, true);
  expect(native.setPinned).toHaveBeenCalledOnce();
  refuse({ status: "error", error: "The registry could not be saved." });
  expect(await first).toEqual({ kind: "refused", message: "The registry could not be saved." });
  expect(webext.isPinning(row)).toBe(false);
  expect(webext.named(row.id)?.pinned).toBe(false);
  await webext.setPinned(row.id, true);
  expect(webext.named(row.id)?.pinned).toBe(true);
  expect(native.setPinned).toHaveBeenCalledTimes(2);
});

test.each([true, false])(
  "a lost pin reply reads the saved value (%s) without repeating the write",
  async (saved) => {
    const { webext, row } = await unpinned();
    native.setPinned.mockRejectedValueOnce(new Error("lost"));
    native.list.mockResolvedValueOnce({ status: "ok", data: [{ ...row, pinned: saved }] });
    expect(await webext.setPinned(row.id, true)).toEqual(saved ? null : { kind: "unconfirmed" });
    expect(webext.named(row.id)?.pinned).toBe(saved);
    expect(webext.isPinning(row)).toBe(false);
    expect(native.setPinned).toHaveBeenCalledExactlyOnceWith(row.id, true);
    expect(native.list).toHaveBeenCalledTimes(2);
  },
);

test("losing both replies leaves the previous pin and releases the button", async () => {
  const { webext, row } = await unpinned();
  native.setPinned.mockRejectedValueOnce(new Error("lost"));
  native.list.mockRejectedValueOnce(new Error("offline"));
  expect(await webext.setPinned(row.id, true)).toEqual({ kind: "unconfirmed" });
  expect(webext.named(row.id)?.pinned).toBe(false);
  expect(webext.isPinning(row)).toBe(false);
});

test("a list read before a confirmed pin cannot put the old value back", async () => {
  const { webext, row } = await unpinned();
  let finish!: (result: { status: "ok"; data: WebExtensionView[] }) => void;
  native.list.mockReturnValueOnce(new Promise((resolve) => (finish = resolve)));
  const stale = webext.refresh();
  native.list.mockResolvedValueOnce({
    status: "ok",
    data: [{ ...row, pinned: true, name: "Updated" }],
  });
  await webext.setPinned(row.id, true);
  finish({ status: "ok", data: [row] });
  await stale;
  expect(webext.named(row.id)).toMatchObject({ name: "Updated", pinned: true });
});

test.each([{ profile_id: "other" }, { install_id: "replacement" }])(
  "a late pin failure belongs to its original installation, not %o",
  async (changed) => {
    const { webext, row } = await unpinned();
    let fail!: (result: { status: "error"; error: string }) => void;
    native.setPinned.mockReturnValueOnce(new Promise((resolve) => (fail = resolve)));
    const pending = webext.setPinned(row.id, true);
    const next = { ...row, ...changed };
    native.list.mockResolvedValueOnce({ status: "ok", data: [next] });
    await webext.refresh();
    expect(webext.isPinning(next)).toBe(false);
    fail({ status: "error", error: "Old failure." });
    expect(await pending).toBeNull();
    expect(webext.error()).toBeNull();
    expect(webext.named(row.id)).toEqual(next);
    expect(native.list).toHaveBeenCalledTimes(2);
  },
);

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
