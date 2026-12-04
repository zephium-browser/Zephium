import { afterEach, beforeEach, expect, test, vi } from "vitest";

const host = vi.hoisted(() => ({
  stored: new Map<string, string>(),
  set: vi.fn(),
  width: vi.fn(),
  disposition: vi.fn(),
}));
vi.mock("$domain/operations/operations", () => ({ waitForDisposition: host.disposition }));
vi.mock("$shared/ipc/bindings", async () => {
  const { mockBindings } = await import("$shared/testing/bindings");
  return mockBindings({
    settingGet: async (key) => host.stored.get(key) ?? null,
    settingSet: host.set,
    sidebarSetWidth: host.width,
    sidebarSetHidden: vi.fn(),
  });
});

beforeEach(() => {
  vi.resetModules();
  host.stored.clear();
  host.width.mockReset();
  host.disposition.mockReset();
  host.set.mockReset().mockImplementation(async (key: string, value: string) => {
    host.stored.set(key, value);
    return { operation_id: null, accepted: true };
  });
  vi.stubGlobal("window", new EventTarget());
});
afterEach(() => vi.useRealTimers());

test("completed and keyboard resizes survive a new sidebar session", async () => {
  const sidebar = await import("../sidebar-mode.svelte");
  await sidebar.init();
  sidebar.beginSidebarResize();
  sidebar.applyDragWidth(386);
  expect(host.set).not.toHaveBeenCalled();
  sidebar.finishSidebarResize(386);
  expect(host.set).toHaveBeenCalledWith("sidebar.width", "330");
  sidebar.applyDragWidth(406);
  expect(host.stored.get("sidebar.width")).toBe("350");
  vi.resetModules();
  const reopened = await import("../sidebar-mode.svelte");
  await reopened.init();
  expect(reopened.expanded()).toBe(350);
  // Native lays out the whole left side: the toolbar beside the sidebar.
  expect(host.width).toHaveBeenLastCalledWith(406, false, expect.any(Number));
});

test("hidden mode keeps its expanded width through a cancelled resize", async () => {
  host.stored.set("sidebar.width", "360");
  host.stored.set("sidebar.mode", "hidden");
  const sidebar = await import("../sidebar-mode.svelte");
  await sidebar.init();
  expect(sidebar.sidebarMode()).toBe("hidden");
  expect(sidebar.expanded()).toBe(360);
  sidebar.beginSidebarResize();
  sidebar.cancelSidebarResize();
  sidebar.adoptResizeWidth(56);
  expect(host.stored.get("sidebar.width")).toBe("180");
  expect(sidebar.sidebarMode()).toBe("hidden");
});

test("only a current, finite native resize saves a rounded width", async () => {
  const sidebar = await import("../sidebar-mode.svelte");
  await sidebar.init();
  const revision = sidebar.sidebarResizeRevision();
  sidebar.adoptResizeWidth(376, revision - 1);
  sidebar.adoptResizeWidth(Number.NaN, revision);
  expect(host.set).not.toHaveBeenCalled();
  sidebar.adoptResizeWidth(445.7, revision);
  expect(host.set).toHaveBeenCalledExactlyOnceWith("sidebar.width", "390");
});

test.each([null, "56", "NaN", "461", "240.5", " 300"])(
  "an absent or invalid saved width %s retains the default",
  async (width) => {
    if (width !== null) host.stored.set("sidebar.width", width);
    const sidebar = await import("../sidebar-mode.svelte");
    await sidebar.init();
    expect(sidebar.expanded()).toBe(240);
    expect(host.width).toHaveBeenLastCalledWith(296, false, expect.any(Number));
  },
);

test.each(["rejected", "failed", "transport", "unconfirmed"])(
  "a %s save can retry the displayed width",
  async (failure) => {
    const sidebar = await import("../sidebar-mode.svelte");
    await sidebar.init();
    vi.useFakeTimers();
    if (failure === "rejected")
      host.set.mockResolvedValueOnce({ accepted: false, operation_id: null });
    else if (failure === "transport") host.set.mockRejectedValueOnce(new Error("offline"));
    else {
      host.set.mockResolvedValueOnce({ accepted: true, operation_id: "0000000000000001" });
      host.disposition.mockResolvedValueOnce(
        failure === "failed"
          ? { state: "timeout" }
          : {
              state: "processed",
              disposition: {
                operation_id: "0000000000000001",
                outcome: "deferred",
                reason: "native_work_pending",
              },
            },
      );
    }
    sidebar.applyDragWidth(406);
    expect(sidebar.expanded()).toBe(350);
    await vi.advanceTimersByTimeAsync(0);
    if (failure === "failed" || failure === "unconfirmed")
      expect(host.disposition).toHaveBeenCalledOnce();
    expect(host.stored.has("sidebar.width")).toBe(false);
    sidebar.applyDragWidth(406);
    await vi.advanceTimersByTimeAsync(0);
    expect(host.stored.get("sidebar.width")).toBe("350");
    sidebar.applyDragWidth(406);
    expect(host.set).toHaveBeenCalledTimes(2);
  },
);

test("hidden card previews live, cancels without saving, and persists only on release", async () => {
  host.stored.set("sidebar.mode", "hidden");
  const sidebar = await import("../sidebar-mode.svelte");
  await sidebar.init();
  sidebar.beginSidebarResize();
  sidebar.applyDragWidth(386);
  expect(sidebar.expanded()).toBe(330);
  expect(sidebar.sidebarResizeActive()).toBe(true);
  expect(host.set).not.toHaveBeenCalled();
  sidebar.cancelSidebarResize();
  expect(sidebar.expanded()).toBe(240);
  expect(host.set).not.toHaveBeenCalled();
  sidebar.beginSidebarResize();
  sidebar.applyDragWidth(56);
  expect(sidebar.expanded()).toBe(180);
  sidebar.finishSidebarResize(56);
  expect(sidebar.sidebarMode()).toBe("hidden");
  expect(host.stored.get("sidebar.width")).toBe("180");
  expect(host.width).toHaveBeenLastCalledWith(236, false, expect.any(Number));
});

test("native hidden capture ignores stale or malformed progress and saves its final selection", async () => {
  host.stored.set("sidebar.mode", "hidden");
  const sidebar = await import("../sidebar-mode.svelte");
  await sidebar.init();
  const revision = sidebar.sidebarResizeRevision();
  const progress = (detail: unknown) =>
    window.dispatchEvent(new CustomEvent("zephium:sidebar-resize-progress", { detail }));
  progress({ width: 386, revision: revision - 1, active: true });
  progress({ width: Number.NaN, revision, active: true });
  progress({ width: "386", revision, active: true });
  expect(sidebar.sidebarResizeActive()).toBe(false);
  progress({ width: 386, revision, active: true });
  expect(sidebar.expanded()).toBe(330);
  expect(sidebar.sidebarResizeActive()).toBe(true);
  expect(host.set).not.toHaveBeenCalled();
  window.dispatchEvent(
    new CustomEvent("zephium:sidebar-width-selected", { detail: { width: 386, revision } }),
  );
  expect(sidebar.sidebarResizeActive()).toBe(false);
  expect(sidebar.sidebarMode()).toBe("hidden");
  expect(host.stored.get("sidebar.width")).toBe("330");
});

test("a settled hidden resize schedules no idle work", async () => {
  vi.useFakeTimers();
  const frame = vi.fn();
  vi.stubGlobal("requestAnimationFrame", frame);
  host.stored.set("sidebar.mode", "hidden");
  const sidebar = await import("../sidebar-mode.svelte");
  await sidebar.init();
  sidebar.beginSidebarResize();
  sidebar.applyDragWidth(330);
  sidebar.finishSidebarResize(330);
  await vi.advanceTimersByTimeAsync(0);
  expect(vi.getTimerCount()).toBe(0);
  const calls = host.width.mock.calls.length;
  await vi.advanceTimersByTimeAsync(10_000);
  expect(vi.getTimerCount()).toBe(0);
  expect(frame).not.toHaveBeenCalled();
  expect(host.width).toHaveBeenCalledTimes(calls);
});
