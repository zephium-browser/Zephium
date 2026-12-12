import { afterEach, expect, test, vi } from "vitest";
import { render } from "vitest-browser-svelte";
import { preferences } from "$domain/preferences";
import { surface } from "$domain/surface";
import { tabs } from "$domain/tabs";
import * as notices from "$session/notice.svelte";
import { revision, tabFixture } from "$shared/testing/fixtures";
import { emitNativeEvent } from "$shared/testing/native-events";
import SidebarHeader from "../components/SidebarHeader.svelte";

const native = vi.hoisted(() => ({
  switcher: vi.fn(async () => true),
  menu: vi.fn(async (..._args: unknown[]) => true),
  run: vi.fn(async (_id: string) => ({ accepted: true, operation_id: null })),
  home: "",
  kind: "default" as "default" | "incognito",
}));

vi.mock("$domain/blocker", async (original) => ({
  ...(await original<typeof import("$domain/blocker")>()),
  blocker: { status: () => ({ protection: "unavailable", applied_enabled: null, site: null }) },
}));
vi.mock("$domain/webext", () => ({ webext: { isAvailable: () => false } }));
vi.mock("$domain/extensions", () => ({ extensions: { activeActions: () => [] } }));
vi.mock("$shared/ipc/bindings", async () => {
  const { mockBindings } = await import("$shared/testing/bindings");
  return mockBindings({
    tabsBootstrap: async () => {},
    runCommand: native.run,
    settingGet: async (key: string) => (key === "tabs.home" ? native.home : null),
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
  native.run.mockClear();
  const notice = notices.notice();
  if (notice) notices.dismiss(notice.id);
  native.home = "";
  native.kind = "default";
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

test("a configured home page offers its native navigation command", async () => {
  native.home = "https://example.com/";
  await preferences.init();
  const screen = await render(SidebarHeader, { compact: false, ontoggle: () => {} });
  const home = screen.getByRole("button", { name: "Home page", exact: true });
  await home.click();
  expect(native.run).toHaveBeenCalledWith("nav.home");
  await screen.rerender({ pageControls: false });
  await expect.element(home).not.toBeInTheDocument();
});

test("Home waits for its command and lets the user retry a refusal", async () => {
  native.home = "https://example.com/";
  await preferences.init();
  let refuse!: () => void;
  native.run.mockImplementationOnce(
    () =>
      new Promise((resolve) => {
        refuse = () => resolve({ accepted: false, operation_id: null });
      }),
  );
  const screen = await render(SidebarHeader, { compact: false, ontoggle: () => {} });
  const home = screen.getByRole("button", { name: "Home page", exact: true });
  await home.click();
  const pending = home.element().getAttribute("aria-busy");
  (home.element() as HTMLButtonElement).click();
  refuse();
  expect(native.run).toHaveBeenCalledOnce();
  expect(pending).toBe("true");
  await expect.element(home).toBeEnabled();
  await expect.poll(() => notices.notice()?.text).toBe("Could not open this page. Try again.");
  await home.click();
  expect(native.run).toHaveBeenCalledTimes(2);
});

test("Home does not send a late failure to a different header", async () => {
  native.home = "https://example.com/";
  await preferences.init();
  let fail!: () => void;
  native.run.mockImplementationOnce(
    () =>
      new Promise((_, reject) => {
        fail = () => reject(new Error("unavailable"));
      }),
  );
  const screen = await render(SidebarHeader, { compact: false, ontoggle: () => {} });
  await screen.getByRole("button", { name: "Home page", exact: true }).click();
  await screen.unmount();
  fail();
  await new Promise((done) => requestAnimationFrame(done));
  expect(notices.notice()).toBeNull();
});

test("the header drops Home when the page is unset or the column gets too narrow", async () => {
  native.home = "https://example.com/";
  await preferences.init();
  const screen = await render(SidebarHeader, { compact: false, ontoggle: () => {} });
  const header = screen.container.querySelector("header")!;
  const home = screen.getByRole("button", { name: "Home page", exact: true });

  header.style.boxSizing = "border-box";
  header.style.width = "220px";
  await expect.element(home).toBeVisible();
  header.style.width = "219px";
  await expect.element(home).not.toBeInTheDocument();
  header.style.width = "220px";
  await expect.element(home).toBeVisible();

  emitNativeEvent("uiCommand", "preference.tabs.home=");
  await expect.element(home).not.toBeInTheDocument();
  expect(native.run).not.toHaveBeenCalled();
});
