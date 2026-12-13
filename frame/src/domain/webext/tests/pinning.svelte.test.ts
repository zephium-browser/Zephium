import { afterEach, beforeEach, describe, expect, test, vi } from "vitest";
import type { WebExtensionView } from "$shared/ipc/bindings";

const native = vi.hoisted(() => ({ list: vi.fn(), setPinned: vi.fn() }));

vi.mock("$shared/ipc/bindings", async () => {
  const { mockBindings } = await import("$shared/testing/bindings");
  return mockBindings({
    webExtensionList: native.list,
    webExtensionSetPinned: native.setPinned,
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
