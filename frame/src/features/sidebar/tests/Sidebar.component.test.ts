import { afterEach, describe, expect, test, vi } from "vitest";
import { cleanup, render } from "vitest-browser-svelte";
import { userEvent } from "vitest/browser";
import { flushSync, tick } from "svelte";
import * as sidebar from "$session/sidebar-mode.svelte";
import * as attention from "$session/attention.svelte";
import * as tools from "$session/tools.svelte";
import { commands } from "$shared/ipc/bindings";
import { IS_WINDOWS } from "$shared/platform";
import SidebarHost from "./SidebarHost.svelte";

// Browser-mode module exports snapshot getters. Select the platform before
// importing Sidebar; run Windows coverage with VITE_SIDEBAR_WINDOWS=true.
vi.mock("$shared/platform", () => {
  const windows = import.meta.env.VITE_SIDEBAR_WINDOWS === "true";
  return { IS_WINDOWS: windows, IS_MAC: !windows };
});
const native = vi.hoisted(() => ({
  set: vi.fn(async () => ({ accepted: true, operation_id: null })),
  guide: vi.fn(async (_width: number | null) => true),
}));
vi.mock("$shared/lib/motion", async (original) => ({
  ...(await original<typeof import("$shared/lib/motion")>()),
  duration: () => 300,
  reducedMotion: () => false,
}));

vi.mock("$shared/ipc/bindings", async () => {
  const { mockBindings } = await import("$shared/testing/bindings");
  return mockBindings({
    settingGet: async (key) => (key === "sidebar.mode" ? "hidden" : null),
    settingSet: native.set,
    sidebarPeek: async () => {},
    sidebarSetWidth: async () => {},
    sidebarSetHidden: async () => {},
    sidebarResize: async () => false,
    sidebarResizeGuide: native.guide,
  });
});

afterEach(async () => {
  await cleanup();
  sidebar.holdShown(false);
  tools.close();
  vi.useRealTimers();
  vi.restoreAllMocks();
});

async function peek(panel = "") {
  await sidebar.init();
  await render(SidebarHost, { panel });
  const aside = document.querySelector<HTMLElement>(".browser-sidebar")!;
  window.dispatchEvent(new CustomEvent("zephium:sidebar-edge", { detail: { near: true } }));
  await expect.poll(() => aside.dataset.peek).toBe("true");
  vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout"] });
  return aside;
}

async function leave(aside: HTMLElement) {
  window.dispatchEvent(new CustomEvent("zephium:sidebar-edge", { detail: { near: false } }));
  aside.dispatchEvent(new PointerEvent("pointerleave"));
  await vi.advanceTimersByTimeAsync(1000);
}

test("a live Essential without a panel does not hold the card open", async () => {
  const aside = await peek();
  expect(aside.querySelector('.essential[data-open="true"]')).not.toBeNull();
  await userEvent.click(aside.querySelector<HTMLButtonElement>(".essential button")!);
  // Keep the real pointer off the next card when testing synthetic exits.
  await userEvent.hover(document.documentElement, { position: { x: window.innerWidth - 1, y: 1 } });
  await leave(aside);
  expect(aside.dataset.peek).toBeUndefined();
});

test("the card stays while native has the pointer over it, and goes when it leaves", async () => {
  const aside = await peek();
  window.dispatchEvent(
    new CustomEvent("zephium:sidebar-edge", { detail: { near: false, over: true } }),
  );
  aside.dispatchEvent(new PointerEvent("pointerleave"));
  await vi.advanceTimersByTimeAsync(1000);
  expect(aside.dataset.peek).toBe("true");
  window.dispatchEvent(
    new CustomEvent("zephium:sidebar-edge", { detail: { near: false, over: false } }),
  );
  await vi.advanceTimersByTimeAsync(1000);
  expect(aside.dataset.peek).toBeUndefined();
});

test("only macOS keeps tracking a visible card after the window blurs", async () => {
  const aside = await peek();
  window.dispatchEvent(
    new CustomEvent("zephium:sidebar-edge", { detail: { near: false, over: true } }),
  );
  window.dispatchEvent(new Event("blur"));
  await vi.advanceTimersByTimeAsync(1000);
  expect(aside.dataset.peek).toBe(IS_WINDOWS ? undefined : "true");

  window.dispatchEvent(
    new CustomEvent("zephium:sidebar-edge", { detail: { near: false, over: false } }),
  );
  await vi.advanceTimersByTimeAsync(1000);
  expect(aside.dataset.peek).toBeUndefined();
});

test("leaving the window clears the last native hit on the card", async () => {
  const aside = await peek();
  window.dispatchEvent(
    new CustomEvent("zephium:sidebar-edge", { detail: { near: true, over: true } }),
  );
  document.documentElement.dispatchEvent(new MouseEvent("mouseleave"));
  await vi.advanceTimersByTimeAsync(1000);
  expect(aside.dataset.peek).toBeUndefined();
});

test.skipIf(IS_WINDOWS).each(["pointer exit", "blur"])(
  "%s cancels a card raise that has yet to complete",
  async (interruption) => {
    await sidebar.init();
    await render(SidebarHost);
    const aside = document.querySelector<HTMLElement>(".browser-sidebar")!;
    let finishRaise!: () => void;
    const pending = new Promise<void>((resolve) => (finishRaise = resolve));
    const native = vi.spyOn(commands, "sidebarPeek").mockReturnValueOnce(pending);
    window.dispatchEvent(
      new CustomEvent("zephium:sidebar-edge", { detail: { near: true, over: true } }),
    );
    expect(native).toHaveBeenCalledExactlyOnceWith(true, true, false);

    if (interruption === "blur") window.dispatchEvent(new Event("blur"));
    else window.dispatchEvent(new CustomEvent("zephium:sidebar-edge", { detail: { near: false } }));
    expect(native).toHaveBeenLastCalledWith(false, false, false);

    finishRaise();
    await pending;
    await new Promise<void>((resolve) => requestAnimationFrame(() => resolve()));
    await tick();
    expect(aside.dataset.peek).toBeUndefined();
    expect(native).toHaveBeenCalledTimes(2);
  },
);

test("a tool on the card stays while the pointer is on it and leaves with it", async () => {
  const aside = await peek();
  tools.open("notes");
  await vi.advanceTimersByTimeAsync(1000);
  expect(aside.dataset.peek).toBe("true");
  aside.dispatchEvent(new PointerEvent("pointerenter"));
  await vi.advanceTimersByTimeAsync(1000);
  expect(aside.dataset.peek).toBe("true");
  await leave(aside);
  expect(aside.dataset.peek).toBeUndefined();
  expect(tools.activeTool()).toBe("notes");
});

test.each(["ui-disclosure-panel", "capture"])("an open %s holds the card", async (panel) => {
  const aside = await peek(panel);
  await leave(aside);
  expect(aside.dataset.peek).toBe("true");
});

test("attention still holds the card until released", async () => {
  const aside = await peek();
  const release = attention.hold();
  try {
    await leave(aside);
    expect(aside.dataset.peek).toBe("true");
  } finally {
    release();
  }
  await vi.advanceTimersByTimeAsync(1000);
  expect(aside.dataset.peek).toBeUndefined();
});

test("a stale input in unfocused chrome does not hold the card", async () => {
  const aside = await peek();
  const input = aside.querySelector("input")!;
  input.focus();
  vi.spyOn(document, "hasFocus").mockReturnValue(false);
  window.dispatchEvent(new Event("blur"));
  await leave(aside);
  expect(document.activeElement).toBe(input);
  expect(aside.dataset.peek).toBeUndefined();
});

test("keyboard focus between sidebar controls keeps the card visible", async () => {
  const aside = await peek();
  vi.spyOn(document, "hasFocus").mockReturnValue(true);
  const input = aside.querySelector("input")!;
  input.focus();
  await userEvent.keyboard("{Tab}");
  const control = aside.querySelector("input + button")!;
  expect(document.activeElement).toBe(control);
  expect(control.matches(":focus-visible")).toBe(true);
  await leave(aside);
  expect(aside.dataset.peek).toBe("true");
  (control as HTMLElement).blur();
  await vi.advanceTimersByTimeAsync(1000);
  expect(aside.dataset.peek).toBeUndefined();
});

test.skipIf(!IS_WINDOWS)("Windows hidden card resizes once from its guide", async () => {
  const aside = await peek();
  const guide = native.guide;
  const handle = aside.querySelector<HTMLElement>('[aria-label="Resize sidebar"]')!;
  expect(handle.getAttribute("aria-disabled")).toBe("false");
  expect(handle.dataset.tauriDragRegion).toBe("false");
  expect(handle.classList.contains("pointer-events-none")).toBe(false);
  // Synthetic pointer events have no browser pointer to capture.
  const capture = vi.spyOn(handle, "setPointerCapture").mockImplementation(() => {});
  handle.dispatchEvent(
    new PointerEvent("pointerdown", { bubbles: true, button: 0, clientX: 240, pointerId: 1 }),
  );
  expect(capture).toHaveBeenCalledWith(1);
  expect(sidebar.sidebarResizeActive()).toBe(true);
  handle.dispatchEvent(
    new PointerEvent("pointermove", { bubbles: true, clientX: 340, pointerId: 1 }),
  );
  // The card holds its width while native draws the guide where it will land.
  await expect.poll(() => guide.mock.lastCall?.[0]).toBe(340);
  expect(aside.style.width).toBe("240px");
  expect(sidebar.sidebarResizeActive()).toBe(true);
  await leave(aside);
  expect(aside.dataset.peek).toBe("true");
  handle.dispatchEvent(
    new PointerEvent("pointermove", { bubbles: true, clientX: 56, pointerId: 1 }),
  );
  await expect.poll(() => guide.mock.lastCall?.[0]).toBe(180);
  expect(aside.style.width).toBe("240px");
  handle.dispatchEvent(new PointerEvent("pointerup", { bubbles: true, clientX: 56, pointerId: 1 }));
  await tick();
  expect(guide).toHaveBeenLastCalledWith(null);
  expect(aside.style.width).toBe("180px");
  expect(sidebar.sidebarResizeActive()).toBe(false);
  expect(sidebar.sidebarMode()).toBe("hidden");
  expect(native.set).toHaveBeenCalledWith("sidebar.width", "180");
});

test.skipIf(IS_WINDOWS)("macOS hidden card resizes live without a native guide", async () => {
  native.guide.mockClear().mockResolvedValue(false);
  const aside = await peek();
  const handle = aside.querySelector<HTMLElement>('[aria-label="Resize sidebar"]')!;
  vi.spyOn(handle, "setPointerCapture").mockImplementation(() => {});
  handle.dispatchEvent(
    new PointerEvent("pointerdown", { bubbles: true, button: 0, clientX: 240, pointerId: 1 }),
  );
  handle.dispatchEvent(
    new PointerEvent("pointermove", { bubbles: true, clientX: 340, pointerId: 1 }),
  );
  await tick();
  expect(aside.style.width).toBe("340px");
  expect(sidebar.sidebarResizeActive()).toBe(true);
  await leave(aside);
  expect(aside.dataset.peek).toBe("true");
  handle.dispatchEvent(
    new PointerEvent("pointermove", { bubbles: true, clientX: 56, pointerId: 1 }),
  );
  await tick();
  expect(aside.style.width).toBe("180px");
  handle.dispatchEvent(new PointerEvent("pointerup", { bubbles: true, clientX: 56, pointerId: 1 }));
  await tick();
  expect(aside.style.width).toBe("180px");
  expect(sidebar.sidebarResizeActive()).toBe(false);
  expect(sidebar.sidebarMode()).toBe("hidden");
  expect(native.guide).not.toHaveBeenCalled();
  expect(native.set).toHaveBeenCalledWith("sidebar.width", "180");
});

test("Escape closes an open tool, after first leaving a field typed in", async () => {
  await sidebar.init();
  const screen = await render(SidebarHost);
  const aside = document.querySelector<HTMLElement>(".browser-sidebar")!;
  tools.open("notes");
  await expect.element(screen.getByRole("textbox", { name: "Tool field" })).toBeVisible();
  const field = aside.querySelector<HTMLInputElement>('input[aria-label="Tool field"]')!;
  field.focus();
  field.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", keyCode: 229, bubbles: true }));
  expect(document.activeElement).toBe(field);
  await userEvent.keyboard("{Escape}");
  expect(document.activeElement).not.toBe(field);
  expect(tools.activeTool()).toBe("notes");
  await userEvent.keyboard("{Escape}");
  expect(tools.activeTool()).toBeNull();
  await expect.element(screen.getByRole("textbox", { name: "Sidebar field" })).toBeVisible();
});

describe(IS_WINDOWS ? "Windows" : "macOS", () => {
  const windows = IS_WINDOWS;
  for (const interruption of ["pin", "visible", "unmount", "reload"] as const) {
    test(`${interruption} ends a peek exactly once`, async () => {
      const native = vi.spyOn(commands, "sidebarPeek");
      const aside = await peek();
      await expect.poll(() => native.mock.calls.some(([raised]) => raised)).toBe(true);
      if (["pin", "visible"].includes(interruption)) {
        window.dispatchEvent(new CustomEvent("zephium:sidebar-edge", { detail: { near: false } }));
        aside.dispatchEvent(new PointerEvent("pointerleave"));
        await vi.advanceTimersByTimeAsync(520);
        // The card is closing, but macOS has not lowered its native chrome yet.
        if (!windows) {
          expect(aside.dataset.peek).toBeUndefined();
          expect(native.mock.calls.filter(([raised]) => !raised)).toHaveLength(0);
        }
        if (interruption === "pin") flushSync(() => sidebar.setMode("default"));
        if (interruption === "visible") flushSync(() => sidebar.holdShown(true));
      } else if (interruption === "unmount") {
        await cleanup();
      } else {
        window.dispatchEvent(new Event("pagehide"));
      }
      await vi.advanceTimersByTimeAsync(1000);
      await cleanup();
      expect(native.mock.calls.filter(([raised]) => !raised)).toHaveLength(1);
    });
  }

  test("unmount cancels a queued peek animation", async () => {
    await sidebar.init();
    await render(SidebarHost);
    const native = vi.spyOn(commands, "sidebarPeek");
    const frames: FrameRequestCallback[] = [];
    vi.spyOn(window, "requestAnimationFrame").mockImplementation((callback) => {
      frames.push(callback);
      return frames.length;
    });
    window.dispatchEvent(new CustomEvent("zephium:sidebar-edge", { detail: { near: true } }));
    await Promise.resolve();
    await cleanup();
    const raisesBeforeFrames = native.mock.calls.filter(([raised]) => raised).length;
    expect(raisesBeforeFrames).toBe(windows ? 0 : 1);
    for (const callback of frames) callback(performance.now());
    expect(native.mock.calls.filter(([raised]) => raised)).toHaveLength(raisesBeforeFrames);
    expect(native.mock.calls.filter(([raised]) => !raised)).toHaveLength(windows ? 0 : 1);
  });
});
