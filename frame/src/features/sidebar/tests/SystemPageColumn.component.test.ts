import { afterEach, expect, test, vi } from "vitest";
import { cleanup, render } from "vitest-browser-svelte";
import * as sidebar from "$session/sidebar-mode.svelte";
import { surface } from "$domain/surface";
import { emitNativeEvent } from "$shared/testing/native-events";
import SidebarHost from "./SidebarHost.svelte";

vi.mock("$shared/ipc/bindings", async () => {
  const { mockBindings } = await import("$shared/testing/bindings");
  return mockBindings({
    settingGet: async (key) => (key === "sidebar.mode" ? "default" : null),
    settingSet: async () => ({ accepted: true, operation_id: null }),
    sidebarPeek: async () => {},
    sidebarSetWidth: async () => {},
    sidebarSetHidden: async () => {},
    sidebarResize: async () => false,
    sidebarResizeGuide: async () => true,
  });
});

afterEach(async () => {
  emitNativeEvent("browserReturn", undefined as never);
  await cleanup();
  surface.dispose();
});

async function column() {
  await sidebar.init();
  await surface.init();
  await render(SidebarHost, {});
  return document.querySelector<HTMLElement>(".browser-sidebar")!;
}

// Tasks and Automations both open as the native "tasks" page in the main view.
test.each(["Tasks", "Automations"])(
  "the left side stays open beside the %s page; a tool in full folds it",
  async () => {
    const aside = await column();
    const open = aside.style.width;
    expect(Number.parseFloat(open)).toBeGreaterThan(sidebar.COMPACT_WIDTH);

    emitNativeEvent("uiCommand", "browser.tasks");
    await expect.poll(() => surface.currentPage()).toBe("tasks");
    expect(aside.style.width).toBe(open);
    expect(aside.dataset.folded).toBeUndefined();

    emitNativeEvent("uiCommand", "browser.notes");
    await expect.poll(() => aside.style.width).toBe(`${sidebar.COMPACT_WIDTH}px`);
  },
);
