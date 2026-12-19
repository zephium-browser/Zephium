import "$styles/global.css";
import { afterEach, expect, test, vi } from "vitest";
import { render } from "vitest-browser-svelte";
import { page, userEvent } from "vitest/browser";
import { flushSync } from "svelte";
import { bookmarkReveal } from "$features/bookmarks";
import { preferences } from "$domain/preferences";
import { surface } from "$domain/surface";
import { tabs } from "$domain/tabs";
import { uiCommands } from "$domain/ui-commands";
import { adoptMode, adoptResizeWidth } from "$session/sidebar-mode.svelte";
import * as notices from "$session/notice.svelte";
import { editTool, toolSession } from "$session/tool-drafts.svelte";
import * as tools from "$session/tools.svelte";
import type { BookmarkCall, BookmarkResponse, BookmarkView } from "$shared/ipc/bindings";
import { emitNativeEvent } from "$shared/testing/native-events";
import { revision, tabFixture, spaceFixture } from "$shared/testing/fixtures";
import Shell from "../Shell.svelte";

const native = vi.hoisted(() => ({ bookmarks: vi.fn(), open: vi.fn() }));
vi.mock("$shared/platform", () => ({
  IS_WINDOWS: import.meta.env.VITE_SIDEBAR_WINDOWS === "true",
  IS_MAC: import.meta.env.VITE_SIDEBAR_WINDOWS !== "true",
}));
vi.mock("$shared/ipc/bindings", async () => {
  const { mockBindings } = await import("$shared/testing/bindings");
  return mockBindings({
    pagePermissionCardHost: async () => {},
    tabsBootstrap: async () => {},
    settingGet: async () => null,
    sidebarSetHidden: async () => {},
    sidebarSetWidth: async () => {},
    bookmarkCall: native.bookmarks,
    browserOpenUrl: native.open,
  });
});

const entry = (id: string, title: string, url: string | null): BookmarkView => ({
  id,
  title,
  url,
  children: url === null ? 1 : 0,
  icon: null,
  parent: null,
});
function list(call: BookmarkCall): BookmarkResponse {
  if (call.kind !== "list") return { kind: "error", error: "invalid" };
  if (call.folder === "1")
    return {
      kind: "listing",
      folder: "1",
      path: [{ id: "1", title: "Reading" }],
      items: [entry("3", "Essay", "https://example.test/essay")],
    };
  return {
    kind: "listing",
    folder: null,
    path: [],
    items: [entry("1", "Reading", null), entry("2", "Docs", "https://example.test/docs")],
  };
}

let version = 0;
function profile(id: string, kind: "default" | "incognito" = "default") {
  const tab = tabFixture();
  emitNativeEvent("itemsChanged", {
    projection_revision: revision(++version),
    profile: { id, name: id, kind },
    spaces: [spaceFixture("space", "Home")],
    active_space_id: "space",
    nodes: [],
    tabs: [tab],
    active: tab.id,
    split_group: null,
  });
}

async function setup() {
  await page.viewport(960, 680);
  await preferences.init();
  await surface.init();
  await tabs.init();
  await uiCommands.init();
  native.bookmarks.mockImplementation(async (_: string, call: BookmarkCall) => list(call));
  native.open.mockResolvedValue({ accepted: true, operation_id: null });
  profile("personal");
  const screen = await render(Shell);
  const bar = screen.getByRole("navigation", { name: "Bookmarks bar" });
  return { screen, bar };
}

function enabled(on: boolean) {
  emitNativeEvent("uiCommand", "preference.sidebar.bookmarks=" + on);
}

afterEach(() => {
  tools.close();
  bookmarkReveal.take();
  adoptMode("default");
  adoptResizeWidth(240);
  const notice = notices.notice();
  if (notice) notices.dismiss(notice.id);
  preferences.dispose();
  surface.dispose();
  tabs.dispose();
  uiCommands.dispose();
  vi.resetAllMocks();
});

test("only an opted-in, expanded Browse sidebar asks for the current profile's bookmarks", async () => {
  const { screen, bar } = await setup();
  expect(native.bookmarks).not.toHaveBeenCalled();
  expect(bar.elements()).toHaveLength(0);
  enabled(true);
  await expect.element(bar.getByRole("button", { name: "Docs" })).toBeVisible();
  expect(native.bookmarks).toHaveBeenCalledExactlyOnceWith("personal", {
    kind: "list",
    folder: null,
  });
  const address = screen.container.querySelector("[data-zephium-address]")!;
  expect(bar.element().getBoundingClientRect().top).toBeGreaterThanOrEqual(
    address.getBoundingClientRect().bottom,
  );
  await bar.getByRole("button", { name: "Docs" }).click();
  expect(native.open).toHaveBeenCalledExactlyOnceWith("https://example.test/docs", false);
  await userEvent.click(bar.getByRole("button", { name: "Docs" }), { button: "middle" });
  expect(native.open).toHaveBeenLastCalledWith("https://example.test/docs", true);

  adoptMode("compact");
  await expect.element(bar).not.toBeInTheDocument();
  profile("private", "incognito");
  adoptMode("default");
  await expect.element(bar).not.toBeInTheDocument();
  expect(native.bookmarks).toHaveBeenCalledTimes(1);
  profile("business");
  await expect.element(bar.getByRole("button", { name: "Docs" })).toBeVisible();
  expect(native.bookmarks).toHaveBeenLastCalledWith("business", { kind: "list", folder: null });
  enabled(false);
  await expect.element(bar).not.toBeInTheDocument();
});

test("a folder opens its contents and All bookmarks opens the full list despite an old search", async () => {
  const { screen, bar } = await setup();
  const draft = toolSession("personal", "bookmarks");
  editTool(draft, { query: "prior search" });
  enabled(true);
  await bar.getByRole("button", { name: "Reading" }).click();
  await expect.element(screen.getByRole("button", { name: /Essay/ })).toBeVisible();
  expect(native.bookmarks).toHaveBeenLastCalledWith("personal", { kind: "list", folder: "1" });
  expect(draft.query).toBe("");
  tools.close();
  editTool(draft, { query: "prior search" });
  await bar.getByRole("button", { name: "All bookmarks" }).click();
  await expect.element(screen.getByRole("button", { name: /Reading/ }).first()).toBeVisible();
  expect(tools.activeTool()).toBe("bookmarks");
  expect(draft.query).toBe("");
  expect(native.bookmarks).toHaveBeenLastCalledWith("personal", { kind: "list", folder: null });
  expect(native.open).not.toHaveBeenCalled();
});

test("closing a shell cannot cancel a later request for the same folder", async () => {
  const { screen, bar } = await setup();
  enabled(true);
  const reading = bar.getByRole("button", { name: "Reading" });
  await expect.element(reading).toBeVisible();
  (reading.element() as HTMLButtonElement).click();
  flushSync();
  bookmarkReveal.requestFolder("personal", "1");
  await screen.unmount();
  expect(bookmarkReveal.take()).toEqual({ profile: "personal", folder: "1" });
});

test.each(["close", "unmount", "unmount before render"])(
  "a folder waiting for the panel is forgotten on %s",
  async (action) => {
    const { screen, bar } = await setup();
    enabled(true);
    const reading = bar.getByRole("button", { name: "Reading" });
    await expect.element(reading).toBeVisible();
    (reading.element() as HTMLButtonElement).click();
    expect(tools.activeTool()).toBe("bookmarks");
    expect(bookmarkReveal.requested()).toEqual({ profile: "personal", folder: "1" });
    if (action === "close") {
      tools.close();
      flushSync();
    } else {
      if (action === "unmount") flushSync();
      await screen.unmount();
    }
    expect(bookmarkReveal.requested()).toBeNull();
  },
);

test("a failed read can be retried once at a time and refused navigation is reported", async () => {
  const { bar } = await setup();
  native.bookmarks.mockRejectedValueOnce(new Error("offline"));
  enabled(true);
  const retry = bar.getByRole("button", { name: "Try again" });
  await expect.element(retry).toBeEnabled();
  let resolve!: (value: BookmarkResponse) => void;
  native.bookmarks.mockImplementationOnce(
    () =>
      new Promise<BookmarkResponse>((done) => {
        resolve = done;
      }),
  );
  await retry.click();
  await expect.element(retry).toBeDisabled();
  resolve(list({ kind: "list", folder: null }));
  const link = bar.getByRole("button", { name: "Docs" });
  native.open.mockResolvedValueOnce({ accepted: false, operation_id: null });
  await link.click();
  await expect.poll(() => notices.notice()?.text).toBe("Could not open this page. Try again.");
  expect(native.bookmarks).toHaveBeenCalledTimes(2);
  await link.click();
  expect(native.open).toHaveBeenCalledTimes(2);
});

test("old profile replies cannot replace the next list or report an error there", async () => {
  const { bar } = await setup();
  let resolve!: (value: BookmarkResponse) => void;
  native.bookmarks.mockImplementationOnce(
    () =>
      new Promise<BookmarkResponse>((done) => {
        resolve = done;
      }),
  );
  enabled(true);
  await expect.poll(() => native.bookmarks.mock.calls.length).toBe(1);
  emitNativeEvent("uiCommand", "bookmark.changed");
  await Promise.resolve();
  profile("business");
  const docs = bar.getByRole("button", { name: "Docs" });
  await expect.element(docs).toBeVisible();
  resolve({ kind: "listing", folder: null, path: [], items: [] });
  await new Promise((done) => requestAnimationFrame(done));
  expect(native.bookmarks).toHaveBeenCalledTimes(2);
  expect(native.bookmarks).toHaveBeenLastCalledWith("business", { kind: "list", folder: null });
  let fail!: (error: Error) => void;
  native.open.mockImplementationOnce(
    () =>
      new Promise((_, reject) => {
        fail = reject;
      }),
  );
  await docs.click();
  await docs.click();
  expect(native.open).toHaveBeenCalledOnce();
  profile("personal");
  await expect.poll(() => native.bookmarks.mock.calls.length).toBe(3);
  fail(new Error("late reply"));
  await new Promise((done) => requestAnimationFrame(done));
  expect(notices.notice()).toBeNull();
  await expect.element(docs).toBeVisible();
});

test("an external edit replaces the old link and a deletion removes it", async () => {
  const { bar } = await setup();
  enabled(true);
  const docs = bar.getByRole("button", { name: "Docs" });
  await expect.element(docs).toBeVisible();
  native.bookmarks.mockResolvedValueOnce({
    kind: "listing",
    folder: null,
    path: [],
    items: [entry("2", "New address", "https://example.test/updated")],
  });
  emitNativeEvent("uiCommand", "bookmark.changed");
  const updated = bar.getByRole("button", { name: "New address" });
  await expect.element(updated).toBeVisible();
  await updated.click();
  expect(native.open).toHaveBeenCalledExactlyOnceWith("https://example.test/updated", false);

  native.bookmarks.mockResolvedValueOnce({ kind: "listing", folder: null, path: [], items: [] });
  emitNativeEvent("uiCommand", "bookmark.changed");
  await expect.element(updated).not.toBeInTheDocument();
  expect(native.bookmarks).toHaveBeenCalledTimes(3);
});

test("a later UI command cannot hide a bookmark edit from the bar", async () => {
  const { bar } = await setup();
  enabled(true);
  const old = bar.getByRole("button", { name: "Docs" });
  await expect.element(old).toBeVisible();
  native.bookmarks.mockResolvedValueOnce({
    kind: "listing",
    folder: null,
    path: [],
    items: [entry("2", "Updated", "https://updated.example.test/")],
  });
  emitNativeEvent("uiCommand", "bookmark.changed");
  emitNativeEvent("uiCommand", "preference.ui.newtab-clock=false");
  await expect.element(old, { timeout: 3000 }).not.toBeInTheDocument();
  await bar.getByRole("button", { name: "Updated" }).click();
  expect(native.open).toHaveBeenCalledExactlyOnceWith("https://updated.example.test/", false);
  expect(native.bookmarks).toHaveBeenCalledTimes(2);
});

test("changes during a refresh queue one more read and cannot open the stale URL", async () => {
  const { bar } = await setup();
  enabled(true);
  const docs = bar.getByRole("button", { name: "Docs" });
  await expect.element(docs).toBeVisible();
  let resolve!: (value: BookmarkResponse) => void;
  native.bookmarks.mockImplementationOnce(
    () =>
      new Promise<BookmarkResponse>((done) => {
        resolve = done;
      }),
  );
  emitNativeEvent("uiCommand", "bookmark.changed");
  await expect.poll(() => native.bookmarks.mock.calls.length).toBe(2);
  for (let i = 0; i < 10; i++) {
    emitNativeEvent("uiCommand", "bookmark.changed");
    await Promise.resolve();
  }
  expect(native.bookmarks).toHaveBeenCalledTimes(2);
  (docs.element() as HTMLButtonElement).click();
  expect(native.open).not.toHaveBeenCalled();
  native.bookmarks.mockResolvedValueOnce({ kind: "listing", folder: null, path: [], items: [] });
  resolve(list({ kind: "list", folder: null }));
  await expect.element(docs).not.toBeInTheDocument();
  expect(native.bookmarks).toHaveBeenCalledTimes(3);
});

test("pending links stay busy while another bookmark opens", async () => {
  const { bar } = await setup();
  native.bookmarks.mockResolvedValueOnce({
    kind: "listing",
    folder: null,
    path: [],
    items: [
      entry("1", "Docs", "https://example.test/docs"),
      entry("2", "News", "https://example.test/news"),
    ],
  });
  let fail!: (error: Error) => void;
  native.open.mockImplementationOnce(
    () =>
      new Promise((_, reject) => {
        fail = reject;
      }),
  );
  enabled(true);
  const docs = bar.getByRole("button", { name: "Docs" });
  await docs.click();
  await bar.getByRole("button", { name: "News" }).click();
  await docs.click();
  expect(native.open).toHaveBeenCalledTimes(2);
  await expect.element(docs).toHaveAttribute("aria-busy", "true");
  fail(new Error("offline"));
  await expect.poll(() => notices.notice()?.text).toBe("Could not open this page. Try again.");
  await docs.click();
  expect(native.open).toHaveBeenCalledTimes(3);
});

test("long and untitled bookmarks leave room for the full list at either sidebar limit", async () => {
  const { bar } = await setup();
  native.bookmarks.mockResolvedValueOnce({
    kind: "listing",
    folder: null,
    path: [],
    items: [
      entry("1", "", "https://notes.example.test/path?query=one"),
      ...Array.from({ length: 100 }, (_, i) =>
        entry(String(i + 2), "Longest title ".repeat(20), "https://example.test/"),
      ),
    ],
  });
  adoptResizeWidth(180);
  enabled(true);
  await expect.element(bar.getByRole("button", { name: "notes.example.test" })).toBeVisible();
  const menu = bar.getByRole("button", { name: "All bookmarks" });
  const count = () => bar.getByRole("button").elements().length;
  await expect.poll(count).toBe(2);
  await expect.element(menu).toBeVisible();
  expect(bar.element().scrollWidth).toBeLessThanOrEqual(bar.element().clientWidth);
  adoptResizeWidth(460);
  await expect.poll(count).toBeGreaterThan(2);
  expect(count()).toBeLessThanOrEqual(6);
  await expect.element(menu).toBeVisible();
  expect(bar.element().scrollWidth).toBeLessThanOrEqual(bar.element().clientWidth);
  expect(native.bookmarks).toHaveBeenCalledOnce();
});
