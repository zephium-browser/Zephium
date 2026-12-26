import { afterEach, beforeEach, describe, expect, test, vi } from "vitest";
import type { WebExtensionView } from "$shared/ipc/bindings";

const native = vi.hoisted(() => ({
  list: vi.fn(),
  setPinned: vi.fn(),
  enable: vi.fn(),
  retry: vi.fn(),
}));

vi.mock("$shared/ipc/bindings", async () => {
  const { mockBindings } = await import("$shared/testing/bindings");
  return mockBindings({
    webExtensionList: native.list,
    webExtensionSetPinned: native.setPinned,
    webExtensionSetEnabled: native.enable,
    webExtensionRetry: native.retry,
  });
});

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

beforeEach(() => {
  vi.resetModules();
  vi.resetAllMocks();
  native.list.mockResolvedValue({ status: "ok", data: [] });
  native.setPinned.mockResolvedValue({ status: "ok", data: null });
});

test("an incomplete first list cannot enable store actions", async () => {
  const webext = await import("../webext.svelte");
  const row = extension("a", false);
  native.list.mockResolvedValueOnce({ status: "ok", data: [{ ...row, pinned: null }] });
  await webext.refresh();
  expect(webext.isAvailable()).toBe(false);
  expect(webext.list()).toEqual([]);
  native.list.mockResolvedValueOnce({ status: "ok", data: [row] });
  await webext.refresh();
  expect(webext.isAvailable()).toBe(true);
  expect(webext.named(row.id)).toEqual(row);
});

async function unpinned() {
  const webext = await import("../webext.svelte");
  const row = extension("a", false);
  native.list.mockResolvedValue({ status: "ok", data: [row] });
  await webext.refresh();
  return { webext, row };
}

test.each(["throw", "rejection", "malformed"])(
  "losing an enable reply (%s) reads the saved state without a second write",
  async (kind) => {
    const { webext, row } = await unpinned();
    native.enable.mockImplementationOnce(() => {
      if (kind === "throw") throw new Error("offline");
      if (kind === "rejection") return Promise.reject(new Error("lost reply"));
      return Promise.resolve({ status: "ok", data: true });
    });
    native.list.mockResolvedValueOnce({
      status: "ok",
      data: [{ ...row, enabled: false, state: "off" }],
    });
    await expect(webext.setEnabled(row, false)).resolves.toBeNull();
    expect(webext.named(row.id)?.enabled).toBe(false);
    expect(native.enable).toHaveBeenCalledExactlyOnceWith(row.id, false);
    expect(native.list).toHaveBeenCalledTimes(2);
  },
);

test("a stale switch or retry cannot change a replacement installation", async () => {
  const { webext, row } = await unpinned();
  const old = { ...row, state: "failed" };
  const next = { ...old, install_id: "new" };
  native.list.mockResolvedValue({ status: "ok", data: [next] });
  await webext.refresh();
  await webext.setEnabled(old, false);
  await webext.retry(old);
  expect(native.enable).not.toHaveBeenCalled();
  expect(native.retry).not.toHaveBeenCalled();
});

test.each([{ profile_id: "other" }, { install_id: "replacement" }])(
  "a late refusal cannot follow the previous installation into %o",
  async (change) => {
    const { webext, row } = await unpinned();
    let refuse!: (result: { status: "error"; error: string }) => void;
    native.enable.mockReturnValueOnce(new Promise((resolve) => (refuse = resolve)));
    const write = webext.setEnabled(row, false);
    native.list.mockResolvedValueOnce({ status: "ok", data: [{ ...row, ...change }] });
    await webext.refresh();
    refuse({ status: "error", error: "Old request" });
    expect(await write).toBeNull();
    expect(webext.error()).toBeNull();
    expect(webext.named(row.id)).toMatchObject(change);
    expect(native.list).toHaveBeenCalledTimes(2);
  },
);

test.each([
  { data: null },
  { data: [null] },
  { data: [{}] },
  { data: "bad list" },
  { data: [{ ...extension("a", false), enabled: "yes" }] },
  { data: [{ ...extension("a", false), pinned: 1 }] },
  { data: [{ ...extension("a", false), state: null }] },
])("a malformed readback (%j) preserves the old row", async ({ data }) => {
  const { webext, row } = await unpinned();
  native.enable.mockResolvedValueOnce({ status: "ok", data: null });
  native.list.mockResolvedValueOnce({ status: "ok", data });
  await expect(webext.setEnabled(row, false)).resolves.toEqual({ kind: "unconfirmed" });
  expect(webext.named(row.id)).toEqual(row);
  expect(webext.isChanging(row)).toBe(false);
});

test.each(["malformed", "error", "rejection"])(
  "a missed startup poll (%s) keeps the last row and follows it until it settles",
  async (failure) => {
    vi.useFakeTimers();
    try {
      const { webext, row } = await unpinned();
      const starting = { ...row, state: "starting" };
      native.list.mockResolvedValueOnce({ status: "ok", data: [starting] });
      if (failure === "rejection") native.list.mockRejectedValueOnce(new Error("reply lost"));
      else if (failure === "error")
        native.list.mockResolvedValueOnce({ status: "error", error: "busy" });
      else native.list.mockResolvedValueOnce({ status: "ok", data: [{ ...row, enabled: null }] });
      await webext.refresh();
      await vi.advanceTimersByTimeAsync(600);
      expect(webext.named(row.id)).toEqual(starting);
      expect(native.list).toHaveBeenCalledTimes(3);
      await vi.advanceTimersByTimeAsync(600);
      expect(webext.named(row.id)).toEqual(row);
      await vi.advanceTimersByTimeAsync(3000);
      expect(native.list).toHaveBeenCalledTimes(4);
    } finally {
      vi.useRealTimers();
    }
  },
);

test("a retry can recover a lost reply from the current installation", async () => {
  const { webext, row } = await unpinned();
  const failed = { ...row, state: "failed" };
  native.list.mockResolvedValueOnce({ status: "ok", data: [failed] });
  await webext.refresh();
  native.retry.mockRejectedValueOnce(new Error("reply lost"));
  await expect(webext.retry(failed)).resolves.toBeNull();
  expect(native.retry).toHaveBeenCalledExactlyOnceWith(row.profile_id, row.install_id);
  expect(webext.named(row.id)?.state).toBe("running");
  await webext.retry(failed);
  expect(native.retry).toHaveBeenCalledOnce();
});

test("a dropped retry response and a stuck read leave the row usable", async () => {
  vi.useFakeTimers();
  try {
    const { webext, row } = await unpinned();
    const failed = { ...row, state: "failed" };
    native.list.mockResolvedValueOnce({ status: "ok", data: [failed] });
    await webext.refresh();
    let finish!: () => void;
    native.retry.mockReturnValueOnce(new Promise<void>((resolve) => (finish = resolve)));
    native.list.mockReturnValueOnce(new Promise(() => {}));
    const retry = webext.retry(failed);
    expect(webext.isChanging(failed)).toBe(true);
    await webext.setEnabled(failed, false);
    await webext.retry(failed);
    expect(native.enable).not.toHaveBeenCalled();
    await vi.advanceTimersByTimeAsync(10_000);
    expect(await retry).toEqual({ kind: "unconfirmed" });
    expect(webext.isChanging(failed)).toBe(false);
    expect(webext.isRetrying()).toBe(false);
    expect(webext.named(row.id)?.state).toBe("failed");
    finish();
    await vi.advanceTimersByTimeAsync(0);
    expect(webext.named(row.id)?.state).toBe("running");
    expect(native.retry).toHaveBeenCalledOnce();
    expect(native.list).toHaveBeenCalledTimes(4);
  } finally {
    vi.useRealTimers();
  }
});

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

describe("pin readback", () => {
  beforeEach(() => {
    vi.useFakeTimers();
  });
  afterEach(() => {
    vi.useRealTimers();
  });

  test.each([true, false])(
    "a superseded readback waits for the current list (saved: %s)",
    async (saved) => {
      const { webext, row } = await unpinned();
      native.setPinned.mockRejectedValueOnce(new Error("lost"));
      let first!: (result: { status: "ok"; data: WebExtensionView[] }) => void;
      let last!: typeof first;
      native.list.mockReturnValueOnce(new Promise((resolve) => (first = resolve)));
      native.list.mockReturnValueOnce(new Promise((resolve) => (last = resolve)));

      const pending = webext.setPinned(row.id, true);
      await vi.advanceTimersByTimeAsync(0);
      expect(native.list).toHaveBeenCalledTimes(2);
      const refresh = webext.refresh();
      first({ status: "ok", data: [row] });
      await vi.advanceTimersByTimeAsync(0);
      expect(webext.isPinning(row)).toBe(true);
      last({ status: "ok", data: [{ ...row, pinned: saved }] });
      await refresh;
      expect(await pending).toEqual(saved ? null : { kind: "unconfirmed" });
      expect(webext.named(row.id)?.pinned).toBe(saved);
      expect(webext.isPinning(row)).toBe(false);
      expect(native.setPinned).toHaveBeenCalledOnce();
      expect(native.list).toHaveBeenCalledTimes(3);
    },
  );

  test("a newer list can confirm the pin while the first readback is still pending", async () => {
    const { webext, row } = await unpinned();
    native.setPinned.mockRejectedValueOnce(new Error("lost"));
    let finish!: (result: { status: "ok"; data: WebExtensionView[] }) => void;
    native.list.mockReturnValueOnce(new Promise((resolve) => (finish = resolve)));
    const pending = webext.setPinned(row.id, true);
    await vi.advanceTimersByTimeAsync(0);
    expect(native.list).toHaveBeenCalledTimes(2);
    native.list.mockResolvedValueOnce({ status: "ok", data: [{ ...row, pinned: true }] });
    await webext.refresh();
    await vi.advanceTimersByTimeAsync(0);
    expect(webext.isPinning(row)).toBe(false);
    finish({ status: "ok", data: [row] });
    expect(await pending).toBeNull();
    expect(webext.named(row.id)?.pinned).toBe(true);
  });

  test.each([true, false])(
    "a stalled pin releases the button and rereads the registry on a late reply (saved: %s)",
    async (saved) => {
      const { webext, row } = await unpinned();
      let finish!: () => void;
      native.setPinned.mockReturnValueOnce(
        new Promise((resolve, reject) => {
          finish = () =>
            saved ? resolve({ status: "ok", data: null }) : reject(new Error("lost"));
        }),
      );
      const pending = webext.setPinned(row.id, true);
      await vi.advanceTimersByTimeAsync(5000);
      expect(webext.isPinning(row)).toBe(false);
      expect(await pending).toEqual({ kind: "unconfirmed" });
      expect(webext.named(row.id)?.pinned).toBe(false);
      expect(native.list).toHaveBeenCalledTimes(2);

      native.list.mockResolvedValueOnce({ status: "ok", data: [{ ...row, pinned: saved }] });
      finish();
      await vi.advanceTimersByTimeAsync(0);
      expect(native.list).toHaveBeenCalledTimes(3);
      expect(webext.named(row.id)?.pinned).toBe(saved);
      expect(native.setPinned).toHaveBeenCalledOnce();
      expect(vi.getTimerCount()).toBe(0);
    },
  );

  test("a late acknowledgement cannot undo a newer unpin", async () => {
    const { webext, row } = await unpinned();
    let finish!: (result: { status: "ok"; data: null }) => void;
    native.setPinned.mockReturnValueOnce(new Promise((resolve) => (finish = resolve)));
    native.list.mockResolvedValueOnce({ status: "ok", data: [{ ...row, pinned: true }] });
    const first = webext.setPinned(row.id, true);
    await vi.advanceTimersByTimeAsync(5000);
    expect(await first).toBeNull();
    expect(webext.named(row.id)?.pinned).toBe(true);
    await webext.setPinned(row.id, false);
    finish({ status: "ok", data: null });
    await vi.advanceTimersByTimeAsync(0);
    expect(webext.named(row.id)?.pinned).toBe(false);
    expect(native.setPinned).toHaveBeenCalledTimes(2);
    expect(native.list).toHaveBeenCalledTimes(3);
  });

  test("a late pin reply does not refresh a replacement installation", async () => {
    const { webext, row } = await unpinned();
    let finish!: (result: { status: "ok"; data: null }) => void;
    native.setPinned.mockReturnValueOnce(new Promise((resolve) => (finish = resolve)));
    const pending = webext.setPinned(row.id, true);
    await vi.advanceTimersByTimeAsync(5000);
    expect(webext.isPinning(row)).toBe(false);
    expect(await pending).toEqual({ kind: "unconfirmed" });
    const next = { ...row, install_id: "replacement" };
    native.list.mockResolvedValueOnce({ status: "ok", data: [next] });
    await webext.refresh();
    finish({ status: "ok", data: null });
    await vi.advanceTimersByTimeAsync(0);
    expect(native.list).toHaveBeenCalledTimes(3);
    expect(webext.named(row.id)).toEqual(next);
  });

  test("a missing readback releases the pin without repeating the write", async () => {
    const { webext, row } = await unpinned();
    native.setPinned.mockRejectedValueOnce(new Error("lost"));
    native.list.mockReturnValueOnce(new Promise(() => {}));
    const pending = webext.setPinned(row.id, true);
    await vi.advanceTimersByTimeAsync(10_000);
    expect(webext.isPinning(row)).toBe(false);
    expect(await pending).toEqual({ kind: "unconfirmed" });
    expect(native.setPinned).toHaveBeenCalledOnce();
    expect(vi.getTimerCount()).toBe(0);
  });
});

test.each(["throw", "unknown", "invalid"])(
  "an invalid pin reply (%s) cannot move the extension without a saved value",
  async (kind) => {
    const { webext, row } = await unpinned();
    native.setPinned.mockImplementationOnce(() => {
      if (kind === "throw") throw new Error("offline");
      return Promise.resolve(
        kind === "unknown" ? { status: "pending" } : { status: "ok", data: true },
      );
    });
    await expect(webext.setPinned(row.id, true)).resolves.toEqual({ kind: "unconfirmed" });
    expect(webext.named(row.id)?.pinned).toBe(false);
    expect(webext.isPinning(row)).toBe(false);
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
