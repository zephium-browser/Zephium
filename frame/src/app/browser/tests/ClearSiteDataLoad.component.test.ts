import "$styles/global.css";
import { afterEach, expect, test, vi } from "vitest";
import { render } from "vitest-browser-svelte";
import { page } from "vitest/browser";
import { tick } from "svelte";
import { emitNativeEvent } from "$shared/testing/native-events";
import { tabFixture, revision, spaceFixture } from "$shared/testing/fixtures";
import { uiCommands } from "$domain/ui-commands";
import { clearRequest } from "$domain/site-data";
import { tabs } from "$domain/tabs";
import { surface } from "$domain/surface";
import * as notices from "$session/notice.svelte";
import Shell from "../Shell.svelte";

const native = vi.hoisted(() => ({ load: vi.fn<() => Promise<void>>(), clear: vi.fn() }));
vi.mock("../WorkWorkspace.svelte", async () => await import("./StageStub.svelte"));
vi.mock("$features/settings", async (original) => {
  const views = await original<typeof import("$features/settings")>();
  return {
    ...views,
    loadClearSiteData: async () => {
      await native.load();
      return views.loadClearSiteData();
    },
  };
});
vi.mock("$shared/ipc/bindings", async () => {
  const { mockBindings } = await import("$shared/testing/bindings");
  return mockBindings({
    captionReplay: async () => {},
    downloadIndicatorRects: async () => false,
    airspaceCuts: async () => false,
    pagePermissionCardHost: async () => {},
    tabsBootstrap: async () => {},
    tabMenuPopup: async () => true,
    chromeModal: async () => {},
    browsingDataCall: native.clear as never,
  });
});

afterEach(() => {
  clearRequest.dismiss();
  const notice = notices.notice();
  if (notice) notices.dismiss(notice.id);
  uiCommands.dispose();
  surface.dispose();
  tabs.dispose();
  vi.resetAllMocks();
});

let version = 0;
function project(profile: string) {
  const tab = tabFixture();
  const other = tabFixture({ id: "other", url: "https://second.example/doc" });
  emitNativeEvent("itemsChanged", {
    projection_revision: revision(++version),
    profile: { id: profile, name: profile, kind: "default" },
    spaces: [spaceFixture("space", "Home")],
    active_space_id: "space",
    nodes: [],
    tabs: [tab, other],
    active: tab.id,
    split_group: null,
  });
}

async function mountShell() {
  await uiCommands.init();
  await surface.init();
  await tabs.init();
  project("first");
  await render(Shell);
}

async function open() {
  await mountShell();
  emitNativeEvent("uiCommand", "page.clearSiteData");
  await expect.poll(() => native.load.mock.calls.length).toBe(1);
}

test("a late tab menu action cannot open a prompt after leaving its profile", async () => {
  await mountShell();
  tabs.openTabMenu("other", 0, 0);
  project("next");
  project("first");
  emitNativeEvent("uiCommand", "tab.clearSiteData");
  await tick();
  expect(clearRequest.pending()).toBeNull();
  expect(native.load).not.toHaveBeenCalled();

  tabs.openTabMenu("other", 0, 0);
  tabs.dispose();
  expect(tabs.takeMenuTargetUrl()).toBeNull();
});

test("a failed confirmation load leaves the next tab command available", async () => {
  native.load.mockRejectedValueOnce(new Error("unavailable"));
  await open();
  await expect.poll(() => notices.notice()?.text).toBe("This view could not be displayed.");
  expect(clearRequest.pending()).toBeNull();

  tabs.openTabMenu("other", 0, 0);
  emitNativeEvent("uiCommand", "tab.clearSiteData");
  await expect
    .element(page.getByRole("dialog"))
    .toHaveTextContent("Clear data for second.example?");
  expect(native.clear).not.toHaveBeenCalled();
  await page.getByRole("button", { name: "Cancel" }).click();
});

test("an earlier load failure cannot dismiss a replacement, even for the same site", async () => {
  let fail!: (error: Error) => void;
  native.load.mockReturnValueOnce(
    new Promise((_, reject) => {
      fail = reject;
    }),
  );
  await open();
  emitNativeEvent("uiCommand", "page.clearSiteData");
  const dialog = page.getByRole("dialog");
  await expect.element(dialog).toHaveTextContent("Clear data for example.com?");
  fail(new Error("first load failed"));
  await new Promise((resolve) => requestAnimationFrame(resolve));
  expect(notices.notice()).toBeNull();
  await expect.element(dialog).toBeVisible();

  project("next");
  await expect.element(dialog).not.toBeInTheDocument();
  expect(native.clear).not.toHaveBeenCalled();
});

test("a profile switch retires a confirmation before its view has loaded", async () => {
  let finish!: () => void;
  native.load.mockReturnValueOnce(
    new Promise((resolve) => {
      finish = resolve;
    }),
  );
  await open();
  project("next");
  await tick();
  finish();
  await expect.poll(clearRequest.pending).toBeNull();
  expect(native.clear).not.toHaveBeenCalled();
  expect(notices.notice()).toBeNull();
});
