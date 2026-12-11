import { afterEach, expect, test, vi } from "vitest";
import { cleanup, render } from "vitest-browser-svelte";
import * as sidebar from "$session/sidebar-mode.svelte";
import { IS_MAC } from "$shared/platform";
import SidebarResizeHandle from "../components/SidebarResizeHandle.svelte";

const native = vi.hoisted(() => ({
  resize: vi.fn(
    async (_width: number | null, enabled: boolean, _revision: number | null) => enabled,
  ),
  guide: vi.fn(async (_width: number | null) => false),
  width: vi.fn(async (_width: number | null, _travel: boolean, _revision: number | null) => {}),
  set: vi.fn(async (_key: string, _value: string) => ({ accepted: true, operation_id: null })),
}));

vi.mock("$shared/platform", () => ({
  IS_MAC: import.meta.env.VITE_SIDEBAR_WINDOWS !== "true",
}));

vi.mock("$shared/ipc/bindings", async () => {
  const { mockBindings } = await import("$shared/testing/bindings");
  return mockBindings({
    sidebarResize: native.resize,
    sidebarResizeGuide: native.guide,
    sidebarSetHidden: async () => {},
    sidebarPeek: async () => {},
    sidebarSetWidth: native.width,
    settingSet: native.set,
    settingGet: async () => null,
  });
});

afterEach(async () => {
  await cleanup();
  sidebar.setPanelExtent(0);
  sidebar.setMode("default");
  vi.clearAllMocks();
  vi.restoreAllMocks();
});

test("leaving for a tool switches the native guide off at the newest revision", async () => {
  const screen = await render(SidebarResizeHandle, { width: 240 });
  await expect.poll(() => native.resize.mock.calls.length).toBeGreaterThan(0);
  // A tool opening advances the revision in the same turn the handle leaves.
  sidebar.setPanelExtent(336);
  screen.unmount();
  await expect.poll(() => native.resize.mock.calls.at(-1)?.[1]).toBe(false);
  expect(native.resize.mock.calls.at(-1)?.[2]).toBe(sidebar.sidebarResizeRevision());
  sidebar.setPanelExtent(0);
});

async function domDrag() {
  native.resize.mockResolvedValueOnce(false);
  const width = sidebar.expanded();
  const screen = await render(SidebarResizeHandle, { width });
  await expect.poll(() => native.resize.mock.calls.length).toBeGreaterThan(0);
  const handle = screen.getByRole("separator", { name: "Resize sidebar" }).element();
  vi.spyOn(handle, "setPointerCapture").mockImplementation(() => {});
  const send = (type: string, clientX: number, pointerId = 1) =>
    handle.dispatchEvent(new PointerEvent(type, { bubbles: true, pointerId, button: 0, clientX }));
  send("pointerdown", width);
  return { handle, send, width };
}

test("a second pointer cannot move, cancel or finish the first pointer's drag", async () => {
  const { handle, send, width } = await domDrag();
  send("pointermove", width + 20);
  send("pointerdown", width - 40, 2);
  send("pointermove", width + 80, 2);
  expect(handle.setPointerCapture).toHaveBeenCalledExactlyOnceWith(1);
  expect(sidebar.expanded()).toBe(IS_MAC ? width + 20 : width);
  for (const type of ["pointerup", "pointercancel", "lostpointercapture"]) {
    send(type, width + 80, 2);
    expect(sidebar.sidebarResizeActive()).toBe(true);
    expect(native.set).not.toHaveBeenCalled();
  }
  send("pointerup", width + 20);
  expect(native.set).toHaveBeenCalledExactlyOnceWith("sidebar.width", String(width + 20));
  sidebar.applyDragWidth(width);
});

test.each(["default", "hidden"] as const)(
  "release uses the final pointer position even when the guide lags behind (%s)",
  async (mode) => {
    sidebar.setMode(mode);
    native.set.mockClear();
    const { send, width } = await domDrag();
    send("pointermove", width + 12);
    send("pointerup", width + 30);
    expect(sidebar.expanded()).toBe(width + 30);
    expect(sidebar.sidebarMode()).toBe(mode);
    expect(native.set).toHaveBeenCalledExactlyOnceWith("sidebar.width", String(width + 30));
    sidebar.applyDragWidth(width);
  },
);

test("lost or refused capture leaves no drag or resize cursor behind", async () => {
  const cursor = document.body.style.cursor;
  const { handle, send, width } = await domDrag();
  send("pointermove", width + 40);
  send("lostpointercapture", width + 40);
  expect(sidebar.sidebarResizeActive()).toBe(false);
  expect(sidebar.expanded()).toBe(width);

  vi.mocked(handle.setPointerCapture).mockImplementationOnce(() => {
    throw new DOMException("Pointer ended", "NotFoundError");
  });
  send("pointerdown", width, 2);
  expect(handle.setPointerCapture).toHaveBeenLastCalledWith(2);
  expect(sidebar.sidebarResizeActive()).toBe(false);
  expect(document.body.style.cursor).toBe(cursor);
  expect(native.set).not.toHaveBeenCalled();
});

test("the DOM resize guide hides below the threshold without replacing the expanded width", async () => {
  const { send, width } = await domDrag();
  send("pointermove", sidebar.SNAP_THRESHOLD - 1);
  await expect.poll(() => native.guide.mock.calls.at(-1)).toEqual([sidebar.COMPACT_WIDTH]);
  expect(sidebar.sidebarMode()).toBe("default");
  expect(sidebar.expanded()).toBe(IS_MAC ? sidebar.MIN_EXPANDED_WIDTH : width);
  expect(native.set).not.toHaveBeenCalled();

  send("pointerup", sidebar.SNAP_THRESHOLD - 1);
  expect(sidebar.sidebarMode()).toBe("hidden");
  expect(sidebar.expanded()).toBe(width);
  expect(native.guide.mock.calls.at(-1)).toEqual([null]);
});

test("the expanded fallback moves live on macOS and waits for release on Windows", async () => {
  const { send, width } = await domDrag();
  const next = width + 20;
  native.width.mockClear();
  send("pointermove", next);
  expect(sidebar.expanded()).toBe(IS_MAC ? next : width);
  expect(native.width.mock.calls).toEqual(IS_MAC ? [[next, false, expect.any(Number)]] : []);
  expect(native.set).not.toHaveBeenCalled();
  if (IS_MAC) window.dispatchEvent(new Event("resize"));
  send("pointerup", next);
  expect(sidebar.expanded()).toBe(next);
  expect(native.width).toHaveBeenLastCalledWith(next, !IS_MAC, expect.any(Number));
  expect(native.set).toHaveBeenCalledExactlyOnceWith("sidebar.width", String(next));
  sidebar.applyDragWidth(width);
});

test.each(["Escape", "blur"])(
  "%s restores the starting width of an expanded drag without saving",
  async (reason) => {
    const { handle, send, width } = await domDrag();
    vi.spyOn(handle, "hasPointerCapture").mockReturnValue(true);
    const release = vi.spyOn(handle, "releasePointerCapture").mockImplementation(() => {
      send("lostpointercapture", width + 40);
    });
    send("pointermove", width + 40);
    expect(sidebar.expanded()).toBe(IS_MAC ? width + 40 : width);
    if (reason === "blur") window.dispatchEvent(new Event("blur"));
    else handle.dispatchEvent(new KeyboardEvent("keydown", { key: reason, bubbles: true }));
    send("pointerup", width + 40);
    expect(release).toHaveBeenCalledExactlyOnceWith(1);
    expect(sidebar.sidebarResizeActive()).toBe(false);
    expect(sidebar.expanded()).toBe(width);
    if (IS_MAC) expect(native.width).toHaveBeenLastCalledWith(width, false, expect.any(Number));
    else expect(native.width).not.toHaveBeenCalled();
    expect(native.set).not.toHaveBeenCalled();
  },
);

test("an external resize cancellation releases the handle for the next pointer", async () => {
  const cursor = document.body.style.cursor;
  const { handle, send, width } = await domDrag();
  vi.spyOn(handle, "hasPointerCapture").mockReturnValue(true);
  const release = vi.spyOn(handle, "releasePointerCapture").mockImplementation((pointerId) => {
    send("lostpointercapture", width + 40, pointerId);
  });
  send("pointermove", width + 40);
  await expect.poll(() => native.guide.mock.calls.at(-1)).toEqual([width + 40]);

  native.resize.mockResolvedValueOnce(false);
  sidebar.expandBriefly();
  expect(sidebar.sidebarResizeActive()).toBe(false);
  await expect.poll(() => native.guide.mock.calls.at(-1)).toEqual([null]);
  expect(release).toHaveBeenCalledExactlyOnceWith(1);
  expect(document.body.style.cursor).toBe(cursor);
  expect(sidebar.expanded()).toBe(width);
  expect(native.set).not.toHaveBeenCalled();

  send("pointerdown", width, 2);
  expect(handle.setPointerCapture).toHaveBeenLastCalledWith(2);
  expect(sidebar.sidebarResizeActive()).toBe(true);
  send("pointercancel", width, 2);
});
