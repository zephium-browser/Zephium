import { afterEach, expect, test, vi } from "vitest";
import { userEvent } from "vitest/browser";
import { render } from "vitest-browser-svelte";
import { tick } from "svelte";
import { emitNativeEvent } from "$shared/testing/native-events";
import { revision, tabFixture } from "$shared/testing/fixtures";
import { tabs } from "$domain/tabs";
import { preferences } from "$domain/preferences";
import { uiCommands } from "$domain/ui-commands";
import * as attention from "$session/attention.svelte";
import type { AddressCompletion } from "$shared/ipc/bindings";
import AddressFieldHost from "./AddressFieldHost.svelte";
import DownloadRequestOverlay from "../components/DownloadRequestOverlay.svelte";

type CompletionReply = { status: "ok"; data: AddressCompletion | null };

const native = vi.hoisted(() => ({
  defaultZoom: "100",
  tabLayout: null as string | null,
  page: null as string | null,
  edit: vi.fn(async () => true),
  run: vi.fn(async (_id: string) => ({ accepted: true, operation_id: null })),
  answer: vi.fn(async () => ({ accepted: true, operation_id: null })),
  navigate: vi.fn(async (_id: string, _input: string) => ({
    accepted: true,
    operation_id: null,
  })),
  complete: vi.fn(async (_requestId: number, _query: string): Promise<CompletionReply> => ({
    status: "ok",
    data: null,
  })),
  prepare: vi.fn(async (_id: string) => ({ status: "ok" as const, data: null })),
}));

vi.mock("$domain/surface", () => ({ surface: { currentPage: () => native.page } }));
vi.mock("$domain/permissions", () => ({
  sitePermissions: { list: async () => null, set: async () => true },
}));
vi.mock("$domain/blocker", async (original) => ({
  ...(await original<typeof import("$domain/blocker")>()),
  blocker: {
    status: () => ({ protection: "unavailable", applied_enabled: null, site: null }),
    refresh: async () => {},
  },
}));

vi.mock("$shared/ipc/bindings", async () => {
  const { mockBindings } = await import("$shared/testing/bindings");
  return mockBindings({
    searchShortcutDefaults: async () => [
      {
        id: "youtube",
        name: "YouTube",
        keywords: ["yt"],
        domain: "youtube.com",
        enabled: true,
        search_url: "https://youtube.com/?q={query}",
        home_url: "https://youtube.com/",
        suggestions: null,
      },
    ],
    tabsBootstrap: async () => {},
    runCommand: native.run,
    launcherEdit: native.edit,
    tabsNavigate: native.navigate,
    addressComplete: native.complete,
    tabsAnswerPageRequest: native.answer as never,
    webExtensionList: async () => ({ status: "ok" as const, data: [] }),
    webExtensionPrepare: native.prepare as never,
    settingGet: async (key: string) =>
      key === "zoom.default"
        ? native.defaultZoom
        : key === "ui.tab-layout"
          ? native.tabLayout
          : null,
  });
});

// The store keeps the newest projection it admitted across tests, so a stamp
// that follows the clock can land behind the last test's when tests run fast.
let clock = Date.now();
const stamp = () => revision((clock += 1));

afterEach(() => {
  tabs.dispose();
  preferences.dispose();
  emitNativeEvent("uiCommand", "");
  uiCommands.dispose();
  native.defaultZoom = "100";
  native.page = null;
  native.edit.mockClear();
  native.run.mockClear();
  native.navigate.mockClear();
  native.complete.mockReset();
  native.complete.mockImplementation(async () => ({ status: "ok", data: null }));
  native.prepare.mockClear();
});

async function field(
  props: { compact?: boolean; sidebarVisible?: boolean; storeAction?: boolean } = {},
  overrides: Partial<Parameters<typeof tabFixture>[0]> = {},
) {
  await tabs.init();
  const tab = tabFixture({
    projection_revision: stamp(),
    url: "https://www.wikipedia.org/wiki/Premium",
    ...overrides,
  });
  emitNativeEvent("itemsChanged", {
    projection_revision: stamp(),
    profile: null,
    spaces: [],
    active_space_id: null,
    nodes: [],
    tabs: [tab],
    active: tab.id,
    split_group: null,
  });
  const screen = await render(AddressFieldHost, props);
  const input = screen.container.querySelector<HTMLInputElement>("[data-zephium-address]")!;
  return { screen, input };
}

test("a click on a page's address edits it here, and only the shortcut opens the launcher", async () => {
  const { screen, input } = await field();
  await screen.getByRole("textbox", { name: /address/iu }).click();
  expect(document.activeElement).toBe(input);
  await expect.poll(() => input.value).toBe("https://www.wikipedia.org/wiki/Premium");
  expect(native.edit).not.toHaveBeenCalled();
});

test("a refused page over the last one shows its own address, without the last page's lock", async () => {
  const { screen, input } = await field(
    {},
    {
      failure: {
        url: "https://blocked-badware.test/win",
        reason: "blocked",
        can_continue: false,
        certificate: null,
        blocked: "badware",
        covers_page: true,
      },
    },
  );
  expect(input.value).toBe("blocked-badware.test");
  // No site to describe: the lock and site details belong to a loaded page.
  expect(screen.container.querySelector("[data-trailing]")?.textContent).toBe("null");
  input.focus();
  await expect.poll(() => input.value).toBe("https://blocked-badware.test/win");
});

test("a first page that could not open keeps its address in the field", async () => {
  const { input } = await field(
    {},
    { url: null, failure: { url: "http://localtest.me/", reason: "unreachable" } },
  );
  expect(input.value).toBe("localtest.me");
  input.focus();
  await expect.poll(() => input.value).toBe("http://localtest.me/");
});

test("the location shortcut on a refused page edits the refused address", async () => {
  await uiCommands.init();
  await field(
    {},
    {
      failure: {
        url: "https://blocked-badware.test/win",
        reason: "blocked",
        can_continue: true,
        certificate: null,
        blocked: "badware",
        covers_page: true,
      },
    },
  );
  emitNativeEvent("uiCommand", "url.focus");
  await expect.poll(() => native.edit.mock.calls.length).toBe(1);
  expect(native.edit).toHaveBeenCalledWith(tabs.activeId(), "https://blocked-badware.test/win");
});

test.each([false, true])(
  "the location shortcut waits for the expanded sidebar, with blur %s",
  async (blur) => {
    await uiCommands.init();
    const { screen, input } = await field({ sidebarVisible: false }, { url: null });
    emitNativeEvent("uiCommand", "url.focus");
    await expect.poll(attention.wanted).toBe(true);
    expect(document.activeElement).not.toBe(input);
    if (blur) window.dispatchEvent(new Event("blur"));
    await screen.rerender({ sidebarVisible: true });
    await tick();
    expect(document.activeElement === input).toBe(!blur);
    expect(attention.wanted()).toBe(false);
  },
);

test("the location shortcut on a page-less compact sidebar opens the launcher", async () => {
  await uiCommands.init();
  const { input } = await field({ compact: true, sidebarVisible: false }, { url: null });
  emitNativeEvent("uiCommand", "url.focus");
  await expect.poll(() => native.run.mock.calls.length).toBe(1);
  expect(native.run).toHaveBeenCalledWith("launcher.toggle");
  expect(document.activeElement).not.toBe(input);
});

test("editing shows the whole address and rests on the host", async () => {
  const { input } = await field();
  expect(input.value).toBe("www.wikipedia.org");
  input.focus();
  await expect.poll(() => input.value).toBe("https://www.wikipedia.org/wiki/Premium");
  input.blur();
  await expect.poll(() => input.value).toBe("www.wikipedia.org");
});

test("a press anywhere else in the chrome ends editing", async () => {
  const { input } = await field();
  const elsewhere = document.createElement("div");
  elsewhere.style.cssText = "width:40px;height:40px";
  document.body.append(elsewhere);

  input.focus();
  expect(document.activeElement).toBe(input);
  elsewhere.dispatchEvent(new PointerEvent("pointerdown", { bubbles: true }));
  expect(document.activeElement).not.toBe(input);
  await expect.poll(() => input.value).toBe("www.wikipedia.org");
  elsewhere.remove();
});

test("the page taking focus from the chrome ends editing", async () => {
  const { input } = await field();
  input.focus();
  window.dispatchEvent(new Event("blur"));
  expect(document.activeElement).not.toBe(input);
});

test("a native blocked-popup projection is visible without changing the address", async () => {
  const { screen, input } = await field();
  const tab = tabs.activeTab()!;
  emitNativeEvent("tabChanged", {
    ...tab,
    projection_revision: stamp(),
    page_request: { kind: "popup", host: "example.com", site: null },
  });
  const card = screen.getByRole("alertdialog");
  await expect.element(card).toHaveTextContent("Pop-up blocked");
  await expect.element(card).toHaveTextContent("example.com");
  await expect.element(card.getByRole("button", { name: "Open" })).toBeVisible();
  expect(input.value).toBe("www.wikipedia.org");
});

test("a page's link for another app asks before it opens", async () => {
  const { screen } = await field();
  const tab = tabs.activeTab()!;
  emitNativeEvent("tabChanged", {
    ...tab,
    projection_revision: stamp(),
    page_request: { kind: "external_app", site: "zoom.us", scheme: "zoommtg", app: "zoom.us" },
    page_request_serial: 4,
  });
  const card = screen.getByRole("alertdialog");
  await expect.element(card).toHaveTextContent("Open zoom.us?");
  await expect.element(card.getByRole("checkbox")).not.toBeChecked();
  await card.getByRole("button", { name: "Cancel" }).click();
  expect(native.answer).toHaveBeenLastCalledWith(tab.id, 4, "dismiss");
});

test("a page that stopped responding offers to wait or reload", async () => {
  const { screen } = await field();
  const tab = tabs.activeTab()!;
  emitNativeEvent("tabChanged", {
    ...tab,
    projection_revision: stamp(),
    page_request: { kind: "unresponsive" },
  });
  const card = screen.getByRole("alertdialog");
  await expect.element(card).toHaveTextContent("This page isn't responding");
  await expect.element(card.getByRole("button", { name: "Wait" })).toBeVisible();
  await expect.element(card.getByRole("button", { name: "Reload" })).toBeVisible();
  emitNativeEvent("tabChanged", {
    ...tab,
    projection_revision: stamp(),
    page_request: null,
  });
  await expect.element(screen.getByRole("alertdialog")).not.toBeInTheDocument();
});

test.each([
  ["vertical", true],
  ["horizontal", false],
] as const)(
  "the download question sits under the field in the %s layout: %s",
  async (layout, inline) => {
    native.tabLayout = layout;
    await preferences.init();
    const { screen } = await field();
    emitNativeEvent("tabChanged", {
      ...tabs.activeTab()!,
      projection_revision: stamp(),
      page_request: {
        kind: "download",
        request: 1,
        site: "https://example.com",
        filename: "a.zip",
        allowed: false,
        unclicked: false,
      },
      page_request_serial: 2,
    });
    if (inline) {
      await expect
        .element(screen.getByRole("alertdialog"))
        .toHaveTextContent("Allow downloads from");
    } else {
      // The top bar asks from the centred overlay instead of spilling the
      // card over the tab row.
      await tick();
      await new Promise((resolve) => setTimeout(resolve, 50));
      expect(screen.container.querySelector("[role=alertdialog]")).toBeNull();
      const overlay = await render(DownloadRequestOverlay);
      await expect
        .element(overlay.getByRole("alertdialog"))
        .toHaveTextContent("Allow downloads from");
      const card = overlay.container.querySelector<HTMLElement>(".download-request")!;
      expect(getComputedStyle(card).position).toBe("fixed");
      expect(getComputedStyle(card).top).toBe(`${Math.round(innerHeight / 2)}px`);
    }
    native.tabLayout = null;
  },
);

const told = (screen: { container: Element }) =>
  JSON.parse(screen.container.querySelector("[data-trailing]")?.textContent ?? "undefined");

async function trailed(change: Record<string, unknown> = {}) {
  const { screen, input } = await field();
  if (Object.keys(change).length > 0) {
    emitNativeEvent("tabChanged", {
      ...tabs.activeTab()!,
      projection_revision: stamp(),
      ...change,
    });
  }
  return { screen, input };
}

test("the trailing controls are told about a secure web page, with nothing wrong with it", async () => {
  const { screen } = await trailed();
  expect(told(screen)).toEqual({
    url: "https://www.wikipedia.org/wiki/Premium",
    security: "secure",
    warning: null,
    capture: null,
    privateWindow: false,
    zoom: null,
    standardZoom: 100,
  });
});

test("an unencrypted page, and one past a certificate warning, are told what is wrong", async () => {
  const { screen } = await trailed({ url: "http://example.com/" });
  await expect.poll(() => told(screen).security).toBe("insecure");
  expect(told(screen).warning).toBe("Connection is not encrypted");

  emitNativeEvent("tabChanged", {
    ...tabs.activeTab()!,
    projection_revision: stamp(),
    url: "https://self-signed.example/",
    certificate_exception: true,
  });
  await expect.poll(() => told(screen).security).toBe("untrusted");
  expect(told(screen).warning).toBe("Certificate not trusted. You chose to continue to this site.");
});

test("the page's zoom is passed on with what pages show at by default", async () => {
  native.defaultZoom = "110";
  await preferences.init();
  const { screen } = await trailed({ zoom: 125 });
  await expect.poll(() => told(screen).zoom).toBe(125);
  expect(told(screen).standardZoom).toBe(110);
});

test("a camera in use is told too", async () => {
  const { screen } = await trailed({ capture: { camera: "active", microphone: "none" } });
  await expect.poll(() => told(screen).capture).toEqual({ camera: "active", microphone: "none" });
});

test("a new tab, an internal page and a blank page have no site to be told of", async () => {
  const blank = await pageWithout({ url: null });
  await expect.poll(() => told(blank)).toBeNull();
  blank.unmount();

  const internal = await pageWithout({ url: null, content: "settings" });
  await expect.poll(() => told(internal)).toBeNull();
  internal.unmount();

  const about = await pageWithout({ url: "about:blank" });
  await expect.poll(() => told(about)).toBeNull();
});

test("a page behind Settings has none either, and the rail draws no trailing controls", async () => {
  native.page = "settings";
  const behind = await field();
  await expect.poll(() => told(behind.screen)).toBeNull();
  behind.screen.unmount();

  native.page = null;
  const rail = await field({ compact: true });
  expect(rail.screen.container.querySelector("[data-trailing]")).toBeNull();
});

test("the field itself carries no site glyph and no zoom badge", async () => {
  const { screen } = await trailed({ url: "http://example.com/", zoom: 90 });
  await expect.poll(() => told(screen).zoom).toBe(90);
  await expect
    .element(screen.getByRole("button", { name: /Site information|Page zoom/u }))
    .not.toBeInTheDocument();
});

async function pageWithout(change: Record<string, unknown>) {
  const { screen, input } = await field();
  emitNativeEvent("tabChanged", {
    ...tabs.activeTab()!,
    projection_revision: stamp(),
    ...change,
  });
  await expect.poll(() => input.value).toBe("");
  return screen;
}

test("address shortcut activates on Space and deactivates on empty Backspace", async () => {
  await preferences.init();
  const { screen, input } = await field();
  await userEvent.fill(input, "yt ");
  await expect.element(screen.getByRole("textbox", { name: "Search YouTube" })).toBeVisible();
  expect(screen.container.querySelector("[data-shortcut='youtube']")).not.toBeNull();
  await userEvent.keyboard("{Backspace}");
  await expect.poll(() => input.value).toBe("");
  expect(screen.container.querySelector("[data-shortcut]")).toBeNull();
});

const instagram: AddressCompletion = {
  kind: "url",
  completion_text: "instagram.com",
  suffix: "tagram.com",
  target: "https://instagram.com",
};

function ghostOf(screen: { container: Element }) {
  return screen.container.querySelector<HTMLElement>("[data-address-ghost]");
}

function ghostSuffixOf(screen: { container: Element }) {
  return screen.container.querySelector<HTMLElement>(".address-ghost-suffix");
}

async function editing(input: HTMLInputElement) {
  input.focus();
  await expect.poll(() => input.value).toContain("https://");
  input.select();
}

function answerInstagram() {
  native.complete.mockImplementation(async (_requestId, query): Promise<CompletionReply> => {
    if (query === "ins") return { status: "ok", data: instagram };
    if (query === "in") {
      return {
        status: "ok",
        data: {
          kind: "url",
          completion_text: "instagram.com",
          suffix: "stagram.com",
          target: "https://instagram.com",
        },
      };
    }
    return { status: "ok", data: null };
  });
}

test("typing a prefix shows an aligned ghost suffix and Enter opens the completed URL", async () => {
  answerInstagram();
  const { screen, input } = await field();
  await editing(input);
  await userEvent.keyboard("ins");
  await expect.poll(() => ghostSuffixOf(screen)?.textContent).toBe("tagram.com");
  expect(input.value).toBe("ins");
  expect(ghostOf(screen)?.querySelector(".address-ghost-prefix")?.textContent).toBe("ins");

  const ghost = ghostOf(screen)!;
  const ghostStyle = getComputedStyle(ghost);
  const inputStyle = getComputedStyle(input);
  expect(ghostStyle.fontFamily).toBe(inputStyle.fontFamily);
  expect(ghostStyle.fontSize).toBe(inputStyle.fontSize);
  expect(ghostStyle.fontWeight).toBe(inputStyle.fontWeight);
  expect(ghostStyle.letterSpacing).toBe(inputStyle.letterSpacing);
  expect(ghostStyle.lineHeight).toBe(inputStyle.lineHeight);
  expect(ghostStyle.pointerEvents).toBe("none");
  const edit = screen.container.querySelector<HTMLElement>(".address-edit")!;
  expect(getComputedStyle(edit).overflow).toBe("clip");
  expect(ghost.getBoundingClientRect().right).toBeLessThanOrEqual(
    edit.getBoundingClientRect().right + 0.5,
  );

  await userEvent.keyboard("{Enter}");
  await expect.poll(() => native.navigate.mock.calls.length).toBe(1);
  expect(native.navigate).toHaveBeenCalledWith(tabs.activeId(), "https://instagram.com");
});

test("Tab and ArrowRight accept the completion into the field without submitting", async () => {
  answerInstagram();
  const { screen, input } = await field();
  await editing(input);
  await userEvent.keyboard("ins");
  await expect.poll(() => ghostOf(screen)).not.toBeNull();
  await userEvent.keyboard("{Tab}");
  await expect.poll(() => input.value).toBe("instagram.com");
  expect(ghostOf(screen)).toBeNull();
  expect(native.navigate).not.toHaveBeenCalled();
  expect(input.selectionStart).toBe("instagram.com".length);

  await userEvent.keyboard("/reels");
  await expect.poll(() => input.value).toBe("instagram.com/reels");

  // ArrowRight accepts only with the caret collapsed at the end.
  input.select();
  await userEvent.keyboard("ins");
  await expect.poll(() => ghostOf(screen)).not.toBeNull();
  await userEvent.keyboard("{ArrowRight}");
  await expect.poll(() => input.value).toBe("instagram.com");
  expect(native.navigate).not.toHaveBeenCalled();
});

test("Backspace clears the suggestion and does not re-request until a new character is typed", async () => {
  answerInstagram();
  const { screen, input } = await field();
  await editing(input);
  await userEvent.keyboard("ins");
  await expect.poll(() => ghostOf(screen)).not.toBeNull();
  const callsBefore = native.complete.mock.calls.length;

  await userEvent.keyboard("{Backspace}");
  await expect.poll(() => input.value).toBe("in");
  expect(ghostOf(screen)).toBeNull();
  await tick();
  expect(native.complete.mock.calls.length).toBe(callsBefore);
});

test("Shift+Enter submits the literal text, and Escape dismisses the suggestion before blurring", async () => {
  answerInstagram();
  const { screen, input } = await field();
  await editing(input);
  await userEvent.keyboard("ins");
  await expect.poll(() => ghostOf(screen)).not.toBeNull();
  await userEvent.keyboard("{Shift>}{Enter}{/Shift}");
  await expect.poll(() => native.navigate.mock.calls.length).toBe(1);
  expect(native.navigate).toHaveBeenLastCalledWith(tabs.activeId(), "ins");

  native.navigate.mockClear();
  native.complete.mockReset();
  answerInstagram();
  input.focus();
  await expect.poll(() => input.value).toContain("https://");
  input.select();
  await userEvent.keyboard("ins");
  await expect.poll(() => ghostOf(screen)).not.toBeNull();
  await userEvent.keyboard("{Escape}");
  await expect.poll(() => ghostOf(screen)).toBeNull();
  expect(document.activeElement).toBe(input);
  expect(native.navigate).not.toHaveBeenCalled();
  await userEvent.keyboard("{Enter}");
  await expect.poll(() => native.navigate.mock.calls.length).toBe(1);
  expect(native.navigate).toHaveBeenLastCalledWith(tabs.activeId(), "ins");
});

test("moving the caret into the middle clears the suffix immediately", async () => {
  answerInstagram();
  const { screen, input } = await field();
  await editing(input);
  await userEvent.keyboard("ins");
  await expect.poll(() => ghostOf(screen)).not.toBeNull();
  await userEvent.keyboard("{ArrowLeft}");
  await expect.poll(() => ghostOf(screen)).toBeNull();
  expect(input.value).toBe("ins");
  await userEvent.keyboard("{ArrowRight}");
  expect(input.value).toBe("ins");
  expect(ghostOf(screen)).toBeNull();
});

test("a late answer for an older prefix never overwrites the newer suggestion", async () => {
  let resolveOlder!: (value: CompletionReply) => void;
  let resolveNewer!: (value: CompletionReply) => void;
  native.complete.mockImplementation((_requestId, query) => {
    if (query === "in") return new Promise<CompletionReply>((resolve) => (resolveOlder = resolve));
    if (query === "ins") return new Promise<CompletionReply>((resolve) => (resolveNewer = resolve));
    return Promise.resolve({ status: "ok" as const, data: null });
  });
  const { screen, input } = await field();
  await editing(input);
  await userEvent.keyboard("ins");
  await expect.poll(() => typeof resolveNewer).toBe("function");

  resolveNewer({ status: "ok", data: instagram });
  await expect.poll(() => ghostSuffixOf(screen)?.textContent).toBe("tagram.com");
  resolveOlder({
    status: "ok",
    data: {
      kind: "url",
      completion_text: "instagram.com",
      suffix: "stagram.com",
      target: "https://instagram.com",
    },
  });
  await tick();
  expect(ghostSuffixOf(screen)?.textContent).toBe("tagram.com");
  expect(input.value).toBe("ins");
});

test("IME composition suspends suggestions until the text is committed", async () => {
  answerInstagram();
  const { screen, input } = await field();
  await editing(input);
  input.dispatchEvent(new CompositionEvent("compositionstart", { bubbles: true }));
  input.value = "in";
  input.dispatchEvent(
    new InputEvent("input", {
      bubbles: true,
      inputType: "insertText",
      data: "n",
      isComposing: true,
    }),
  );
  await tick();
  expect(native.complete).not.toHaveBeenCalled();
  expect(ghostOf(screen)).toBeNull();

  input.value = "ins";
  input.dispatchEvent(new CompositionEvent("compositionend", { bubbles: true, data: "ins" }));
  await expect.poll(() => ghostSuffixOf(screen)?.textContent).toBe("tagram.com");
});

test("the top bar hides the store install row while the sidebar keeps it", async () => {
  const { webext } = await import("$domain/webext");
  await webext.refresh();
  const listing =
    "https://chromewebstore.google.com/detail/dark-reader/eimadpbcbfnmbkopoojfekhnkhdbieeh";
  const topbar = await field({ compact: false, storeAction: false }, { url: listing });
  expect(topbar.screen.container.querySelector("[data-extension-store-install]")).toBeNull();
  expect(topbar.screen.container.textContent).not.toContain("Add to Zephium");
  topbar.screen.unmount();

  const sidebar = await field({ compact: false, storeAction: true }, { url: listing });
  await expect
    .poll(() => sidebar.screen.container.querySelector("[data-extension-store-install]"))
    .not.toBeNull();
  const install = sidebar.screen.container.querySelector<HTMLElement>(
    "[data-extension-store-install]",
  )!;
  expect(install).not.toBeNull();
  expect(install.textContent?.trim()).toBe("Add to Zephium");
  install.click();
  await expect.poll(() => native.prepare.mock.calls.length).toBe(1);
  expect(native.prepare).toHaveBeenCalledWith(tabs.activeId());
  sidebar.screen.unmount();
});
