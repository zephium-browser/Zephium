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
import AddressFieldHost from "./AddressFieldHost.svelte";

const native = vi.hoisted(() => ({
  defaultZoom: "100",
  page: null as string | null,
  edit: vi.fn(async () => true),
  run: vi.fn(async (_id: string) => ({ accepted: true, operation_id: null })),
  answer: vi.fn(async () => ({ accepted: true, operation_id: null })),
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
    tabsAnswerPageRequest: native.answer as never,
    settingGet: async (key: string) => (key === "zoom.default" ? native.defaultZoom : null),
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
});

async function field(
  props: { compact?: boolean; sidebarVisible?: boolean } = {},
  overrides: Partial<Parameters<typeof tabFixture>[0]> = {},
) {
  await tabs.init();
  const tab = tabFixture({
    projection_revision: stamp(),
    url: "https://www.wikipedia.org/wiki/Premium",
    ...overrides,
  });
  showTab(tab);
  const screen = await render(AddressFieldHost, props);
  const input = screen.container.querySelector<HTMLInputElement>("[data-zephium-address]")!;
  return { screen, input };
}

function showTab(tab: ReturnType<typeof tabFixture>, profile = "first") {
  emitNativeEvent("itemsChanged", {
    projection_revision: stamp(),
    profile: { id: profile, name: profile, kind: "named" },
    spaces: [],
    active_space_id: null,
    nodes: [],
    tabs: [tab],
    active: tab.id,
    split_group: null,
  });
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

test.each(["tab", "profile"])("an address search ends when the %s changes", async (change) => {
  await preferences.init();
  const { screen, input } = await field();
  await userEvent.fill(input, "yt birds");
  const tab = tabs.activeTab()!;
  showTab({ ...tab, projection_revision: stamp(), title: "Updated" });
  await tick();
  expect(input.value).toBe("yt birds");
  expect(screen.container.querySelector("[data-shortcut='youtube']")).not.toBeNull();

  showTab(
    tabFixture({ id: change === "tab" ? "other" : tab.id, projection_revision: stamp() }),
    change === "profile" ? "second" : "first",
  );
  await tick();
  expect(input.value).toBe("example.com");
  expect(screen.container.querySelector("[data-shortcut]")).toBeNull();
  expect(document.activeElement).not.toBe(input);
  input.focus();
  expect(input.value).toBe("https://example.com/");
});

test("a deferred location shortcut cannot take focus in another profile", async () => {
  await uiCommands.init();
  const { screen, input } = await field({ sidebarVisible: false }, { url: null });
  emitNativeEvent("uiCommand", "url.focus");
  await expect.poll(attention.wanted).toBe(true);
  showTab(tabs.activeTab()!, "second");
  await screen.rerender({ sidebarVisible: true });
  await tick();
  expect(document.activeElement).not.toBe(input);
  expect(attention.wanted()).toBe(false);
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
