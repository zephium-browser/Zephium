import "$styles/global.css";
import { afterEach, expect, test, vi } from "vitest";
import { render } from "vitest-browser-svelte";
import { page } from "vitest/browser";
import { emitNativeEvent } from "$shared/testing/native-events";
import { tabFixture, revision, spaceFixture } from "$shared/testing/fixtures";
import { tabs } from "$domain/tabs";
import { preferences } from "$domain/preferences";
import { surface } from "$domain/surface";
import { uiCommands } from "$domain/ui-commands";
import Shell from "../Shell.svelte";

// Windows: the toolbar must leave room for the native caption buttons.
vi.mock("$shared/platform", () => ({ IS_MAC: false, IS_WINDOWS: true }));
vi.mock("../WorkWorkspace.svelte", async () => await import("./StageStub.svelte"));
vi.mock("$shared/ipc/bindings", async () => {
  const { mockBindings } = await import("$shared/testing/bindings");
  return mockBindings({
    addressComplete: async () => ({ status: "ok" as const, data: null }),
    captionReplay: async () => {},
    downloadIndicatorRects: async () => false,
    airspaceCuts: async () => false,
    pagePermissionCardHost: async () => {},
    settingGet: async () => null,
    searchShortcutDefaults: async () => [],
    runCommand: async (id) => {
      emitNativeEvent("uiCommand", id);
      return { accepted: true, operation_id: null };
    },
    tabsBootstrap: async () => {},
    sidebarSetHidden: async () => {},
  });
});

afterEach(() => {
  uiCommands.dispose();
  preferences.dispose();
  surface.dispose();
  tabs.dispose();
  vi.clearAllMocks();
});

type Box = { name: string; left: number; right: number; top: number; bottom: number };

function box(name: string, element: Element | null | undefined): Box | null {
  if (!element) return null;
  const rect = element.getBoundingClientRect();
  if (rect.width === 0 || rect.height === 0) return null;
  return { name, left: rect.left, right: rect.right, top: rect.top, bottom: rect.bottom };
}

/** The toolbar's controls left to right, as they are actually laid out. */
function toolbarRow(container: HTMLElement): Box[] {
  const q = (selector: string) => container.querySelector(selector);
  return [
    box("space", q(".toolbar-left .space-chip")),
    box("modes", q(".top-modes")),
    box("back", q(".top-nav button:nth-of-type(1)")),
    box("forward", q(".top-nav button:nth-of-type(2)")),
    box("reload", q(".top-nav button:nth-of-type(3)")),
    box("address", q(".toolbar-center .address-field")),
    box("extensions", q(".top-extensions")),
    box("bookmarks", q(".top-bookmarks")),
    box("account", q(".toolbar-right .account-anchor")),
    box("caption", q(".caption-reserve")),
  ].filter((entry): entry is Box => entry !== null);
}

async function showTopBar(spaceName: string) {
  await preferences.init();
  await surface.init();
  await tabs.init();
  const tab = tabFixture({ url: "https://gemini.google.com/app/some/long/path?q=1" });
  emitNativeEvent("itemsChanged", {
    projection_revision: revision(71),
    profile: { id: "profile", name: "Personal", kind: "default" },
    spaces: [spaceFixture("space", spaceName)],
    active_space_id: "space",
    nodes: [],
    tabs: [tab],
    active: tab.id,
    split_group: null,
  });
  const screen = await render(Shell);
  emitNativeEvent("uiCommand", "preference.ui.tab-layout=horizontal");
  await expect.poll(() => screen.container.querySelector(".top-toolbar")).not.toBeNull();
  await expect
    .poll(() => screen.container.querySelector(".toolbar-right .account-anchor"))
    .not.toBeNull();
  return screen;
}

const WIDTHS = [480, 500, 600, 640, 680, 760, 900, 1024, 1280, 1920];

test("top bar controls never overlap one another or the caption buttons at any width", async () => {
  await page.viewport(1280, 720);
  const screen = await showTopBar("A Space with a rather long descriptive name");
  for (const width of WIDTHS) {
    await page.viewport(width, 720);
    await new Promise(requestAnimationFrame);
    const row = toolbarRow(screen.container);
    const names = row.map((entry) => entry.name);
    // The controls that must always be reachable stay on screen.
    for (const required of ["space", "back", "forward", "reload", "address", "account"]) {
      expect(names, `${required} at ${width}px`).toContain(required);
    }
    expect(names, `caption reserve at ${width}px`).toContain("caption");
    for (let index = 1; index < row.length; index += 1) {
      const before = row[index - 1]!;
      const after = row[index]!;
      expect(
        before.right,
        `${before.name} overlaps ${after.name} at ${width}px`,
      ).toBeLessThanOrEqual(after.left + 1);
    }
    const last = row[row.length - 1]!;
    expect(last.right, `row overflows the window at ${width}px`).toBeLessThanOrEqual(width + 1);
    expect(row[0]!.left, `row starts off screen at ${width}px`).toBeGreaterThanOrEqual(0);
    // The address keeps a usable floor.
    const address = row.find((entry) => entry.name === "address")!;
    expect(address.right - address.left, `address width at ${width}px`).toBeGreaterThanOrEqual(
      width < 600 ? 111 : 139,
    );
  }
});

test("back, forward and reload sit directly against the address, after Space and mode", async () => {
  await page.viewport(1280, 720);
  const screen = await showTopBar("Home");
  for (const width of [680, 1280, 1920]) {
    await page.viewport(width, 720);
    await new Promise(requestAnimationFrame);
    const row = toolbarRow(screen.container);
    const at = (name: string) => row.find((entry) => entry.name === name)!;
    expect(at("space").right).toBeLessThanOrEqual(at("back").left);
    expect(at("modes").right).toBeLessThanOrEqual(at("back").left);
    expect(at("forward").left - at("back").right, `nav gap at ${width}px`).toBeLessThanOrEqual(4);
    expect(at("reload").left - at("forward").right).toBeLessThanOrEqual(4);
    expect(
      at("address").left - at("reload").right,
      `nav to address at ${width}px`,
    ).toBeGreaterThanOrEqual(0);
    expect(
      at("address").left - at("reload").right,
      `nav to address at ${width}px`,
    ).toBeLessThanOrEqual(4);
  }
});

test("inside the address, the URL text and trailing buttons never overlap", async () => {
  await page.viewport(680, 720);
  const screen = await showTopBar("Home");
  for (const width of [480, 680, 1280]) {
    await page.viewport(width, 720);
    await new Promise(requestAnimationFrame);
    const field = screen.container.querySelector(".toolbar-center .address-field")!;
    const pill = field.getBoundingClientRect();
    // The URL is painted only inside its clip; the input box may run past it.
    const input = field.querySelector(".address-clip")!.getBoundingClientRect();
    const buttons = [...field.querySelectorAll("button")]
      .map((button) => button.getBoundingClientRect())
      .filter((rect) => rect.width > 0 && rect.left >= input.left);
    for (const rect of buttons) {
      expect(rect.left, `button inside pill at ${width}px`).toBeGreaterThanOrEqual(pill.left - 1);
      expect(rect.right, `button inside pill at ${width}px`).toBeLessThanOrEqual(pill.right + 1);
      expect(input.right, `URL text runs under a button at ${width}px`).toBeLessThanOrEqual(
        rect.left + 1,
      );
    }
  }
});

test("the top bar has one New Tab button, on the tab strip, and one address field", async () => {
  await page.viewport(1280, 720);
  const screen = await showTopBar("Home");
  const visible = [...screen.container.querySelectorAll(".top-chrome button")].filter(
    (button) =>
      button.getAttribute("aria-label") === "New tab" && button.getBoundingClientRect().width > 0,
  );
  expect(visible).toHaveLength(1);
  expect(visible[0]!.closest(".top-tabs")).not.toBeNull();
  expect(document.querySelectorAll("[data-zephium-address]")).toHaveLength(1);
  // Empty toolbar space keeps dragging the window.
  expect(
    screen.container.querySelector(".top-toolbar")?.hasAttribute("data-tauri-drag-region"),
  ).toBe(true);
  expect(
    screen.container.querySelector(".toolbar-main")?.hasAttribute("data-tauri-drag-region"),
  ).toBe(true);
});

test("switching back to the left sidebar leaves no top bar behind", async () => {
  await page.viewport(1024, 720);
  const screen = await showTopBar("Home");
  emitNativeEvent("uiCommand", "preference.ui.tab-layout=vertical");
  await expect.poll(() => screen.container.querySelector(".top-chrome")).toBeNull();
  expect(screen.container.querySelector(".shell")?.getAttribute("data-layout")).toBe("sidebar");
  expect(screen.container.querySelector(".top-nav")).toBeNull();
  expect(document.querySelectorAll("[data-zephium-address]")).toHaveLength(1);
});
