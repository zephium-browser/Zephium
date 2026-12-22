import "$styles/global.css";
import { afterEach, beforeAll, expect, test, vi } from "vitest";
import { render } from "vitest-browser-svelte";
import { commands as testCommands, page, userEvent } from "vitest/browser";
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

/** What the window was asked to do by the drag script Tauri ships. */
const windowCommands = vi.fn<(command: string) => void>();

beforeAll(async () => {
  const dragScript = await testCommands.readFile("../vendor/tauri/src/window/scripts/drag.js");
  vi.stubGlobal("__TAURI_INTERNALS__", { invoke: windowCommands });
  const script = document.createElement("script");
  script.textContent = dragScript.replace("__TEMPLATE_os_name__", JSON.stringify("windows"));
  document.head.append(script);
});

/** Presses at a point as the pointer would; answers what the window did. */
function pressAt(x: number, y: number, detail = 1): string | undefined {
  windowCommands.mockClear();
  document.elementFromPoint(x, y)?.dispatchEvent(
    new MouseEvent("mousedown", {
      bubbles: true,
      cancelable: true,
      composed: true,
      button: 0,
      detail,
      clientX: x,
      clientY: y,
    }),
  );
  return windowCommands.mock.calls[0]?.[0];
}

const DRAG = "plugin:window|start_dragging";
const TOGGLE_MAXIMIZE = "plugin:window|internal_toggle_maximize";

/** The unbroken stretches of a row, in pixels, that move the window. */
function dragStretches(row: Element, upTo: number): number[] {
  const rect = row.getBoundingClientRect();
  const y = rect.top + rect.height / 2;
  const stretches: number[] = [];
  let run = 0;
  for (let x = Math.ceil(rect.left); x < upTo; x += 1) {
    if (pressAt(x, y) === DRAG) run += 1;
    else if (run > 0) {
      stretches.push(run);
      run = 0;
    }
  }
  if (run > 0) stretches.push(run);
  return stretches;
}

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

const WIDTHS = [480, 500, 544, 599, 600, 619, 620, 640, 680, 760, 900, 1024, 1280, 1920];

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

test("utility tray popover opens below the address bar unclipped and opaque in top bar mode", async () => {
  await page.viewport(1280, 720);
  const screen = await showTopBar("Home");
  const field = screen.container.querySelector<HTMLElement>(".toolbar-center .address-field")!;
  const trigger = field.querySelector<HTMLButtonElement>(".utilities-trigger")!;
  expect(trigger).not.toBeNull();

  await userEvent.click(trigger);

  const panel = field.querySelector<HTMLElement>('.ui-disclosure-panel[data-open="true"]');
  expect(panel).not.toBeNull();
  expect(panel!.getAttribute("data-menu-material")).toBe("opaque");

  const fieldRect = field.getBoundingClientRect();
  const triggerRect = trigger.getBoundingClientRect();
  const panelRect = panel!.getBoundingClientRect();
  expect(panelRect.width).toBeGreaterThan(100);
  expect(panelRect.height).toBeGreaterThan(20);
  expect(panelRect.top).toBeGreaterThanOrEqual(triggerRect.bottom);
  expect(panelRect.bottom).toBeGreaterThan(fieldRect.bottom + 20);

  // No ancestor in the top bar may clip the popover with overflow hidden/clip.
  for (const selector of [
    ".toolbar-center .address-field",
    ".toolbar-center",
    ".toolbar-main",
    ".top-toolbar",
    ".top-chrome",
  ]) {
    const ancestor = screen.container.querySelector<HTMLElement>(selector)!;
    expect(ancestor, selector).not.toBeNull();
    const style = getComputedStyle(ancestor);
    for (const prop of [style.overflow, style.overflowX, style.overflowY]) {
      expect(prop, `${selector} overflow`).not.toBe("hidden");
      expect(prop, `${selector} overflow`).not.toBe("clip");
    }
  }
});

test("no bare drag region cuts the top bar's own drag region short", async () => {
  await page.viewport(1280, 720);
  const screen = await showTopBar("Home");
  emitNativeEvent("uiCommand", "preference.ui.bookmarks-bar=true");
  await expect.poll(() => screen.container.querySelector(".bookmarks-bar-scroll")).not.toBeNull();
  const chrome = screen.container.querySelector(".top-chrome")!;
  const regions = [chrome, ...chrome.querySelectorAll("[data-tauri-drag-region]")];
  expect(regions.length).toBeGreaterThan(4);
  for (const region of regions) {
    expect(["deep", "false"], region.className).toContain(
      region.getAttribute("data-tauri-drag-region"),
    );
  }
  const bar = chrome.querySelector(".bookmarks-bar-scroll")!.getBoundingClientRect();
  expect(pressAt(bar.right - 40, bar.top + bar.height / 2)).toBe(DRAG);
});

test("both rows keep a place to move the window by at any width", async () => {
  await page.viewport(1280, 720);
  const screen = await showTopBar("A Space with a rather long descriptive name");
  for (const width of [480, 544, 599, 680, 1280]) {
    await page.viewport(width, 720);
    await new Promise(requestAnimationFrame);
    const q = (selector: string) => screen.container.querySelector(selector)!;
    // The native caption buttons cover their reserve, so it does not count.
    const caption = q(".caption-reserve").getBoundingClientRect().left;
    const toolbar = dragStretches(q(".top-toolbar"), caption);
    const strip = dragStretches(q(".top-tabs"), width);
    expect(Math.max(...toolbar), `toolbar at ${width}px`).toBeGreaterThanOrEqual(24);
    expect(Math.max(...strip), `tab strip at ${width}px`).toBeGreaterThanOrEqual(24);

    for (const gap of screen.container.querySelectorAll(".top-drag-gap")) {
      const rect = gap.getBoundingClientRect();
      const [x, y] = [rect.left + rect.width / 2, rect.top + rect.height / 2];
      expect(pressAt(x, y), `press at ${width}px`).toBe(DRAG);
      expect(pressAt(x, y, 2), `double press at ${width}px`).toBe(TOGGLE_MAXIMIZE);
    }
  }
});

test("the empty tab strip beside the last tab moves and maximizes the window", async () => {
  await page.viewport(1280, 720);
  const screen = await showTopBar("Home");
  const scroll = screen.container.querySelector(".top-tabs-scroll")!.getBoundingClientRect();
  const [x, y] = [scroll.right - 60, scroll.top + scroll.height / 2];
  expect(document.elementFromPoint(x, y)?.className).toContain("top-tabs-scroll");
  expect(pressAt(x, y)).toBe(DRAG);
  expect(pressAt(x, y, 2)).toBe(TOGGLE_MAXIMIZE);
});

test("a press on a control or a tab is never taken as a window drag", async () => {
  await page.viewport(1280, 720);
  const screen = await showTopBar("Home");
  for (const width of [544, 1280]) {
    await page.viewport(width, 720);
    await new Promise(requestAnimationFrame);
    const controls = [
      ...screen.container.querySelectorAll(
        ".top-chrome button, .top-chrome .address-field, .top-chrome .browse-tab",
      ),
    ]
      .map((element) => ({ element, rect: element.getBoundingClientRect() }))
      .filter(({ rect }) => rect.width > 0 && rect.height > 0);
    expect(controls.length).toBeGreaterThan(6);
    for (const { element, rect } of controls) {
      const name = `${element.getAttribute("aria-label") ?? element.className} at ${width}px`;
      for (const at of [0.25, 0.5, 0.75]) {
        const [x, y] = [rect.left + rect.width * at, rect.top + rect.height / 2];
        if (!element.contains(document.elementFromPoint(x, y))) continue;
        expect(pressAt(x, y), name).toBeUndefined();
        expect(pressAt(x, y, 2), name).toBeUndefined();
      }
    }
  }
});
