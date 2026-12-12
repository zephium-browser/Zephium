import { afterEach, expect, test, vi } from "vitest";
import { render } from "vitest-browser-svelte";
import { preferences } from "$domain/preferences";
import { surface } from "$domain/surface";
import { tabs } from "$domain/tabs";
import { uiCommands } from "$domain/ui-commands";
import * as attention from "$session/attention.svelte";
import { revision, tabFixture } from "$shared/testing/fixtures";
import { emitNativeEvent } from "$shared/testing/native-events";
import SidebarHeader from "../components/SidebarHeader.svelte";

const native = vi.hoisted(() => ({
  switcher: vi.fn(async () => true),
  menu: vi.fn(async (..._args: unknown[]) => true),
  kind: "default" as "default" | "incognito",
  available: false,
  actions: [] as unknown[],
  invoke: vi.fn(async (..._args: unknown[]) => {}),
}));

vi.mock("$domain/blocker", async (original) => ({
  ...(await original<typeof import("$domain/blocker")>()),
  blocker: { status: () => ({ protection: "unavailable", applied_enabled: null, site: null }) },
}));
vi.mock("$domain/webext", () => ({ webext: { isAvailable: () => native.available } }));
vi.mock("$domain/extensions", () => ({
  extensions: { activeActions: () => native.actions, invoke: native.invoke },
}));
vi.mock("$shared/ipc/bindings", async () => {
  const { mockBindings } = await import("$shared/testing/bindings");
  return mockBindings({
    tabsBootstrap: async () => {},
    runCommand: async () => ({ accepted: true, operation_id: null }),
    settingGet: async () => null,
    sidebarMenuPopup: native.menu,
    tabSwitcherOpen: native.switcher,
  });
});

let clock = Date.now();
const stamp = () => revision((clock += 1));

afterEach(() => {
  tabs.dispose();
  surface.dispose();
  preferences.dispose();
  native.menu.mockClear();
  native.switcher.mockClear();
  native.invoke.mockClear();
  native.kind = "default";
  native.available = false;
  native.actions = [];
  // A hold from a test never reaches the next one.
  window.dispatchEvent(new CustomEvent("zephium:popover-closed"));
});

async function rail(over: Parameters<typeof tabFixture>[0]) {
  await tabs.init();
  const tab = tabFixture({ projection_revision: stamp(), ...over });
  emitNativeEvent("itemsChanged", {
    projection_revision: stamp(),
    profile: { id: "p1", name: "Personal", kind: native.kind },
    spaces: [],
    active_space_id: null,
    nodes: [],
    tabs: [tab],
    active: tab.id,
    split_group: null,
  });
  const screen = await render(SidebarHeader, { compact: true, ontoggle: () => {} });
  await screen.getByRole("button", { name: "Sidebar options" }).click();
  return native.menu.mock.calls.at(-1)!;
}

// x, y, siteProtected, canHide, canClearData, extensions, manageExtensions
const offersClearData = (call: unknown[]) => call[4];

test("the rail's menu offers to clear the data of a web page's site", async () => {
  expect(offersClearData(await rail({ url: "https://example.com/a" }))).toBe(true);
});

test("a new tab and a blank page have no site, so no data to clear", async () => {
  expect(offersClearData(await rail({ url: null }))).toBe(false);
});

test("an internal page has no site to clear either", async () => {
  expect(offersClearData(await rail({ url: "https://example.com/", content: "settings" }))).toBe(
    false,
  );
});

test("a private window keeps nothing, so offers nothing to clear", async () => {
  native.kind = "incognito";
  expect(offersClearData(await rail({ url: "https://example.com/" }))).toBe(false);
});

test("the header leaves switching tabs to its keys", async () => {
  for (const compact of [false, true]) {
    const screen = await render(SidebarHeader, { compact, ontoggle: () => {} });
    expect(screen.container.querySelector('[aria-label="Switch tabs"]')).toBeNull();
    await screen.unmount();
  }
  expect(native.switcher).not.toHaveBeenCalled();
});

const menuAction = (presentsPopup: boolean) => ({
  runtime: { install_id: "install-a", generation: "g" },
  revision: "r1",
  label: "Dark Reader",
  badge: "",
  unread_badge: false,
  enabled: true,
  presents_popup: presentsPopup,
  icon_rgba_base64: null,
});

test("a popup chosen from the rail menu holds the column out until it closes", async () => {
  await uiCommands.init();
  native.available = true;
  native.actions = [menuAction(true)];
  await rail({ url: "https://example.com/" });
  emitNativeEvent("uiCommand", "extension.action=install-a");
  await expect.poll(() => native.invoke.mock.calls.length).toBe(1);
  // The popup takes the keyboard, so the column stays out until it closes.
  expect(attention.wanted()).toBe(true);
  window.dispatchEvent(new CustomEvent("zephium:popover-closed"));
  expect(attention.wanted()).toBe(false);

  native.actions = [{ ...menuAction(true), enabled: false }];
  emitNativeEvent("uiCommand", "extension.action=install-a");
  await Promise.resolve();
  expect(native.invoke).toHaveBeenCalledTimes(1);
  expect(attention.wanted()).toBe(false);

  // An action that dispatches instead of presenting a popup holds nothing.
  native.actions = [menuAction(false)];
  emitNativeEvent("uiCommand", "extension.action=install-a");
  await expect.poll(() => native.invoke.mock.calls.length).toBe(2);
  expect(attention.wanted()).toBe(false);
});
