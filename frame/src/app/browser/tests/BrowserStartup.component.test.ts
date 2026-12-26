import { beforeEach, expect, test, vi } from "vitest";
import { page } from "vitest/browser";
import { render } from "vitest-browser-svelte";
import { emitNativeEvent } from "$shared/testing/native-events";
import { revision, spaceFixture, tabFixture } from "$shared/testing/fixtures";
import BrowserApp from "../BrowserApp.svelte";

const native = vi.hoisted(() => ({
  bootstrap: vi.fn(async () => {}),
  reveal: vi.fn(async () => true),
}));

vi.mock("$shared/ipc/bindings", async () => {
  const { mockBindings } = await import("$shared/testing/bindings");
  return mockBindings({
    tabsBootstrap: native.bootstrap,
    uiReady: native.reveal,
    uiInfo: async () => ({ material: "none" }),
    settingGet: async () => null,
    settingSet: async () => ({ accepted: true, operation_id: null }),
    operationsReconcile: async () => [],
    updateStatus: async () => ({ state: "unavailable" }),
    updateHighlights: async () => null,
    aboutInfo: async () => ({ version: "1.0.5", os: "Windows", arch: "x86_64" }),
    keymapEntries: async () => [],
    webExtensionList: async () => ({ status: "ok", data: [] }),
    blockerStatus: async () => ({ status: "error", error: null }),
    downloadCall: async () => ({
      kind: "updates",
      entries: [],
      removed: [],
      cleanup: { running: false, error: null },
    }),
    pagePermissionCardHost: async () => {},
    sidebarSetHidden: async () => {},
    sidebarSetWidth: async () => {},
    sidebarPeek: async () => {},
    sidebarResize: async () => false,
    sidebarResizeGuide: async () => false,
    swipeRegion: async () => false,
  });
});

beforeEach(() => {
  vi.clearAllMocks();
});

test("disposing a pending browser never requests a reveal", async () => {
  const screen = await render(BrowserApp);
  await expect.poll(() => native.bootstrap.mock.calls.length).toBe(1);
  await screen.unmount();
  await new Promise((resolve) => setTimeout(resolve, 0));
  expect(native.reveal).not.toHaveBeenCalled();
});

test("native reveal sees the restored tab even when the first snapshot went missing", async () => {
  await page.viewport(900, 640);
  let atReveal: string | null | undefined;
  native.reveal.mockImplementationOnce(async () => {
    atReveal = document
      .querySelector("[data-zephium-active-tab]")
      ?.getAttribute("data-zephium-active-tab");
    return true;
  });
  const screen = await render(BrowserApp);
  await expect
    .poll(() => native.reveal.mock.calls.length > 0 || native.bootstrap.mock.calls.length >= 2, {
      timeout: 5000,
    })
    .toBe(true);
  expect(native.reveal).not.toHaveBeenCalled();
  expect(native.bootstrap).toHaveBeenCalledTimes(2);

  const tab = tabFixture();
  emitNativeEvent("itemsChanged", {
    projection_revision: revision(2),
    profile: { id: "p", name: "Personal", kind: "default" },
    spaces: [spaceFixture("home", "Home", { tabs: 1 })],
    active_space_id: "home",
    nodes: [
      { id: tab.id, parent_id: null, section: "today", kind: { type: "tab", tab_id: tab.id } },
    ],
    tabs: [tab],
    active: tab.id,
    split_group: null,
  });
  await expect.poll(() => native.reveal.mock.calls.length).toBe(1);
  expect(atReveal).toBe(tab.id);
  await expect.element(screen.getByRole("button", { name: tab.title, exact: true })).toBeVisible();
});
