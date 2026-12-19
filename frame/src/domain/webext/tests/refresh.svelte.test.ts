import { beforeEach, expect, test, vi } from "vitest";
import type { WebExtensionView } from "$shared/ipc/bindings";

const native = vi.hoisted(() => ({
  list: vi.fn(),
  prepare: vi.fn(),
  confirm: vi.fn(),
  accessListen: vi.fn(),
}));

vi.mock("$shared/ipc/bindings", async () => {
  const { mockBindings } = await import("$shared/testing/bindings");
  return mockBindings({
    webExtensionList: native.list,
    webExtensionPrepare: native.prepare,
    webExtensionConfirm: native.confirm,
  });
});

vi.mock("$shared/ipc/native-events", () => ({
  events: { webExtensionAccessRequested: { listen: native.accessListen } },
}));

function extension(id: string): WebExtensionView {
  return {
    profile_id: "profile",
    install_id: `install-${id}`,
    id,
    name: id,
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
    pinned: false,
  };
}

type Listed = { status: "ok"; data: WebExtensionView[] };

beforeEach(() => {
  vi.resetModules();
  vi.resetAllMocks();
});

test("an older starting row cannot extend the single retry after confirmation", async () => {
  const webext = await import("../webext.svelte");
  vi.useFakeTimers();
  try {
    const row = { ...extension("reader"), state: "starting" };
    native.list.mockResolvedValueOnce({ status: "ok", data: [row] });
    await webext.refresh();
    native.prepare.mockResolvedValueOnce({
      status: "ok",
      data: { ...extension("editor"), review_id: "r", update: false, from_file: false },
    });
    native.confirm.mockResolvedValueOnce({ status: "ok", data: null });
    native.list.mockResolvedValue({ status: "ok", data: [null] });
    await webext.prepare("tab");
    await webext.confirm("r");
    expect(webext.isInstalling()).toBe(true);
    await vi.advanceTimersByTimeAsync(3000);
    expect(webext.isInstalling()).toBe(false);
    expect(native.confirm).toHaveBeenCalledOnce();
    expect(native.list).toHaveBeenCalledTimes(3);
    expect(webext.list()).toEqual([row]);
  } finally {
    vi.useRealTimers();
  }
});

test("a stale starting row allows one missed poll, then waits for a new read", async () => {
  const webext = await import("../webext.svelte");
  vi.useFakeTimers();
  try {
    const row = extension("reader");
    const starting = { ...row, state: "starting" };
    native.list.mockResolvedValueOnce({ status: "ok", data: [starting] });
    native.list.mockResolvedValue({ status: "error", error: "offline" });
    await webext.refresh();
    await vi.advanceTimersByTimeAsync(3000);
    expect(native.list).toHaveBeenCalledTimes(3);
    expect(webext.list()).toEqual([starting]);

    native.list.mockResolvedValueOnce({ status: "ok", data: [starting] });
    native.list.mockResolvedValueOnce({ status: "ok", data: [row] });
    await webext.refresh();
    await vi.advanceTimersByTimeAsync(3000);
    expect(native.list).toHaveBeenCalledTimes(5);
    expect(webext.list()).toEqual([row]);
  } finally {
    vi.useRealTimers();
  }
});

test("a manual read replaces the pending startup timer", async () => {
  const webext = await import("../webext.svelte");
  vi.useFakeTimers();
  try {
    const row = extension("reader");
    native.list.mockResolvedValueOnce({ status: "ok", data: [{ ...row, state: "starting" }] });
    await webext.refresh();
    let finish!: (value: Listed) => void;
    native.list.mockReturnValueOnce(new Promise((resolve) => (finish = resolve)));
    const pending = webext.refresh();
    await vi.advanceTimersByTimeAsync(600);
    finish({ status: "ok", data: [row] });
    await pending;
    expect(native.list).toHaveBeenCalledTimes(2);
    expect(webext.list()).toEqual([row]);
  } finally {
    vi.useRealTimers();
  }
});

test("a slower older list read cannot replace a newer one", async () => {
  const webext = await import("../webext.svelte");
  let settleOlder!: (value: Listed) => void;
  let settleNewer!: (value: Listed) => void;
  native.list.mockReturnValueOnce(new Promise((resolve) => (settleOlder = resolve)));
  native.list.mockReturnValueOnce(new Promise((resolve) => (settleNewer = resolve)));

  const older = webext.refresh();
  const newer = webext.refresh();
  settleNewer({ status: "ok", data: [extension("newer")] });
  await newer;
  expect(webext.list().map((entry) => entry.id)).toEqual(["newer"]);

  settleOlder({ status: "ok", data: [extension("older")] });
  await older;
  expect(webext.list().map((entry) => entry.id)).toEqual(["newer"]);
});
test.each(["windows", "mac", "unsupported"])(
  "a failed initial read keeps only the management link on supported platforms (%s)",
  async (platform) => {
    vi.doMock("$shared/platform", () => ({
      IS_WINDOWS: platform === "windows",
      IS_MAC: platform === "mac",
    }));
    try {
      const webext = await import("../webext.svelte");
      native.list.mockResolvedValueOnce({ status: "error", error: "offline" });
      await webext.refresh();
      expect(webext.canManage()).toBe(platform !== "unsupported");
      expect(webext.isAvailable()).toBe(false);
      expect(webext.listFailed()).toBe(true);
      native.list.mockResolvedValueOnce({ status: "ok", data: [] });
      await webext.refresh();
      expect(webext.listFailed()).toBe(false);
      expect(webext.isAvailable()).toBe(true);
    } finally {
      vi.doUnmock("$shared/platform");
    }
  },
);

test("a new profile never inherits a list or removal request, even if its read fails", async () => {
  const webext = await import("../webext.svelte");
  const old = extension("reader");
  const current = { ...old, profile_id: "new", install_id: "replacement" };
  native.list.mockResolvedValueOnce({ status: "ok", data: [old] });
  await webext.refreshProfile(old.profile_id);
  webext.requestRemoval(old.id);
  let finish!: (value: Listed) => void;
  native.list.mockReturnValueOnce(new Promise((resolve) => (finish = resolve)));
  const late = webext.refresh();
  native.list.mockRejectedValueOnce(new Error("offline"));
  const changed = webext.refreshProfile(current.profile_id);
  expect(webext.list()).toEqual([]);
  expect(webext.isAvailable()).toBe(false);
  await changed;
  finish({ status: "ok", data: [old] });
  await late;
  expect(webext.listFailed()).toBe(true);
  expect(webext.list()).toEqual([]);
  native.list.mockResolvedValueOnce({ status: "ok", data: [current] });
  await webext.refresh();
  expect(webext.list()).toEqual([current]);
  expect(webext.isRemovalRequested(old.id)).toBe(false);
});

test.each([
  { data: null },
  { data: {} },
  { data: [null] },
  { data: [extension("a"), { ...extension("b"), install_id: null }] },
  { data: [{ ...extension("a"), enabled: null }] },
])("a malformed list stays retryable (%j)", async ({ data }) => {
  const webext = await import("../webext.svelte");
  native.list.mockResolvedValueOnce({ status: "ok", data });
  await webext.refreshProfile("profile");
  expect(webext.listFailed()).toBe(true);
  expect(webext.isAvailable()).toBe(false);
  expect(webext.list()).toEqual([]);
  native.list.mockResolvedValueOnce({ status: "ok", data: [extension("a")] });
  await webext.refresh();
  expect(webext.listFailed()).toBe(false);
  expect(webext.isAvailable()).toBe(true);
});

test("a mismatched profile cannot publish a partial registry", async () => {
  const webext = await import("../webext.svelte");
  const item = extension("a");
  native.list.mockResolvedValueOnce({ status: "ok", data: [item] });
  await webext.refreshProfile(item.profile_id);
  native.list.mockResolvedValueOnce({
    status: "ok",
    data: [extension("b"), { ...extension("c"), profile_id: "other" }],
  });
  await webext.refresh();
  expect(webext.listFailed()).toBe(true);
  expect(webext.list()).toEqual([item]);
});

test("leaving a profile cancels startup polling and retires its last response", async () => {
  const webext = await import("../webext.svelte");
  vi.useFakeTimers();
  try {
    native.list.mockResolvedValueOnce({
      status: "ok",
      data: [{ ...extension("a"), state: "starting" }],
    });
    await webext.refreshProfile("profile");
    let finish!: (value: Listed) => void;
    native.list.mockReturnValueOnce(new Promise((resolve) => (finish = resolve)));
    const pending = webext.refresh();
    await webext.refreshProfile(null);
    finish({ status: "ok", data: [extension("a")] });
    await pending;
    await vi.advanceTimersByTimeAsync(600);
    expect(native.list).toHaveBeenCalledTimes(2);
    expect(webext.list()).toEqual([]);
    expect(webext.isListing()).toBe(false);
  } finally {
    vi.useRealTimers();
  }
});

test("a timed out registry read cannot replace the retry when it eventually returns", async () => {
  const webext = await import("../webext.svelte");
  vi.useFakeTimers();
  try {
    let finish!: (value: Listed) => void;
    native.list.mockReturnValueOnce(new Promise((resolve) => (finish = resolve)));
    const pending = webext.refresh();
    await vi.advanceTimersByTimeAsync(10_000);
    expect(webext.listFailed()).toBe(true);
    await pending;
    native.list.mockResolvedValueOnce({ status: "ok", data: [extension("new")] });
    await webext.refresh();
    finish({ status: "ok", data: [extension("old")] });
    await vi.advanceTimersByTimeAsync(0);
    expect(webext.listFailed()).toBe(false);
    expect(webext.list().map((row) => row.id)).toEqual(["new"]);
  } finally {
    vi.useRealTimers();
  }
});
