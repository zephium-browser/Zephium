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
