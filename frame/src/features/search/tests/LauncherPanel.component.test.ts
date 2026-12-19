import { preferences } from "$domain/preferences";
import { tick } from "svelte";
import { afterEach, expect, test, vi } from "vitest";
import { render } from "vitest-browser-svelte";
import { page, userEvent } from "vitest/browser";
import { CheckListIcon, Note01Icon } from "@hugeicons/core-free-icons";
import "$styles/panel.css";
import { IS_MAC, IS_WINDOWS } from "$shared/platform";
const primary = IS_MAC ? "Meta" : "Control";
import { emitNativeEvent } from "$shared/testing/native-events";
import type { PanelLayout, PanelState, SearchResult } from "$shared/ipc/bindings";
import LauncherPanel from "../components/LauncherPanel.svelte";

const native = vi.hoisted(() => ({
  context: {
    window_id: "window",
    profile_id: "profile",
    space_id: "space",
    session_id: "0000000000000001",
    request_id: "",
  },
  search: vi.fn(async (_query: string, _request: string) => true),
  run: vi.fn(async (..._args: unknown[]) => ({ accepted: true, operation_id: null })),
  layout: vi.fn(async (_layout: PanelLayout) => {}),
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
    settingGet: async () => null,
    launcherSearch: native.search,
    launcherRun: native.run,
    panelLayout: native.layout,
  });
});
afterEach(() => {
  preferences.dispose();
  vi.clearAllMocks();
  delete document.documentElement.dataset.theme;
  delete document.documentElement.dataset.material;
  document.querySelector("#glass")?.remove();
});

/** Stands in for the native shapes, which a browser test has no way to draw,
 *  at exactly the rectangles the launcher reported. */
function glass(layout: PanelLayout) {
  document.querySelector("#glass")?.remove();
  const layer = document.createElement("div");
  layer.id = "glass";
  layer.style.cssText = "position:fixed;inset:0;z-index:-1;pointer-events:none";
  for (const [rect, radius] of [
    [layout.field, (layout.field.height ?? 0) / 2],
    [layout.sheet, 24],
  ] as const) {
    if (!rect) continue;
    const shape = document.createElement("div");
    shape.style.cssText = `position:absolute;left:${rect.x}px;top:${rect.y}px;width:${rect.width}px;height:${rect.height}px;border-radius:${radius}px;backdrop-filter:blur(28px) saturate(1.6);background:color-mix(in srgb, var(--color-chrome) 42%, transparent);box-shadow:inset 0 0.5px 0 rgb(255 255 255 / 0.28),inset 0 0 0 0.5px rgb(255 255 255 / 0.14),0 18px 48px rgb(0 0 0 / 0.28)`;
    layer.append(shape);
  }
  document.body.append(layer);
}

const context: PanelState = {
  switcher: null,
  ...native.context,
  revision: "0000000000000001",
  visible: true,
  profile_name: "Personal",
  error: false,
  corner_radius: 20,
  seed: null,
  seed_tab: null,
  mini: false,
};
const destinations = [
  { kind: "tasks" as const, label: "Tasks", icon: CheckListIcon },
  { kind: "notes" as const, label: "Notes", icon: Note01Icon },
];
const search = (title: string): SearchResult => ({
  kind: "search",
  title,
  detail: "DuckDuckGo",
  icon: null,
  action: { type: "OpenUrl", url: `https://duckduckgo.com/?q=${title}` },
});
const visit = (title: string, url: string): SearchResult => ({
  kind: "history",
  title,
  detail: url,
  icon: null,
  action: { type: "OpenUrl", url },
});

async function reply(
  query: string,
  results: SearchResult[],
  completion: string | null = null,
  pending = false,
) {
  await vi.waitFor(() => expect(native.search.mock.calls.at(-1)?.[0]).toBe(query));
  const owner = { ...native.context, request_id: native.search.mock.calls.at(-1)![1] };
  emitNativeEvent("searchChanged", {
    context: owner,
    query,
    results,
    completion,
    pending,
  });
  return owner;
}

test("Enter before any answer arrives runs once, against that exact request", async () => {
  const screen = await render(LauncherPanel, { props: { context, destinations } });
  const input = screen.getByRole("combobox");
  await input.fill("rust");
  await userEvent.keyboard("{Enter}");
  const owner = await reply("rust", [search("rust")]);
  await vi.waitFor(() =>
    expect(native.run).toHaveBeenCalledExactlyOnceWith(search("rust").action, owner, false),
  );
  // A later answer for the same query must not replay the action.
  emitNativeEvent("searchChanged", {
    context: owner,
    query: "rust",
    completion: null,
    pending: false,
    results: [search("rust"), search("rust book")],
  });
  expect(native.run).toHaveBeenCalledTimes(1);
});

test("a click on a kept row waits for the row in a later part of the answer", async () => {
  const screen = await render(LauncherPanel, { props: { context, destinations } });
  const input = screen.getByRole("combobox");
  await input.fill("rust");
  await reply("rust", [search("rust"), visit("Rust Book", "https://doc.rust-lang.org/book/")]);

  // A replacement is in flight; the previous rows stay on screen and clickable.
  await input.fill("rust b");
  await screen.getByRole("option", { name: /Rust Book/u }).click();
  expect(native.run).not.toHaveBeenCalled();

  // The first part of the answer carries only the local rows; history follows.
  const owner = await reply(
    "rust b",
    [search("rust b"), visit("Rust Blog", "https://blog.rust-lang.org/")],
    null,
    true,
  );
  emitNativeEvent("searchChanged", {
    context: owner,
    query: "rust b",
    results: [search("rust b"), visit("Rust Book", "https://doc.rust-lang.org/book/")],
    completion: null,
    pending: false,
  });
  await vi.waitFor(() =>
    expect(native.run).toHaveBeenCalledExactlyOnceWith(
      { type: "OpenUrl", url: "https://doc.rust-lang.org/book/" },
      owner,
      false,
    ),
  );
});

test("ArrowUp from the typed action selects and runs the last suggestion", async () => {
  const bookmark: SearchResult = {
    kind: "bookmark",
    title: "Gmail",
    detail: "mail.google.com",
    icon: null,
    action: { type: "OpenUrl", url: "https://mail.google.com/" },
  };
  const screen = await render(LauncherPanel, { props: { context, destinations } });
  await screen.getByRole("combobox").fill("gma");
  const owner = await reply("gma", [search("gma"), bookmark]);
  await userEvent.keyboard("{ArrowUp}");
  await expect
    .element(screen.getByRole("option", { name: /Gmail/u }))
    .toHaveAttribute("aria-selected", "true");
  await userEvent.keyboard("{Enter}");
  await vi.waitFor(() =>
    expect(native.run).toHaveBeenCalledExactlyOnceWith(bookmark.action, owner, false),
  );
});

test("opened for a mini window, the field says where the address goes", async () => {
  const screen = await render(LauncherPanel, {
    props: { context: { ...context, mini: true }, destinations },
  });
  await expect
    .element(screen.getByRole("combobox", { name: "Open in a mini window" }))
    .toBeVisible();
});

test("opened for a mini window, it offers sites and no app actions", async () => {
  const screen = await render(LauncherPanel, {
    props: {
      context: { ...context, mini: true },
      destinations,
      onCapture: async (text: string) => text,
    },
  });
  await expect.element(screen.getByRole("button", { name: "Tasks" })).not.toBeInTheDocument();
  await screen.getByRole("combobox").fill("tasks");
  await reply("tasks", [search("tasks")]);
  await expect.element(screen.getByRole("option", { name: /tasks/iu }).first()).toBeVisible();
  await expect.poll(() => screen.getByRole("option").elements().length).toBe(1);
});

test("an obsolete answer cannot put its rows back on screen", async () => {
  const screen = await render(LauncherPanel, { props: { context, destinations } });
  await screen.getByRole("combobox").fill("rust");
  const owner = await reply("rust", [search("rust"), search("rust book")]);
  await screen.getByRole("combobox").fill("@notes rust");
  await reply("@notes rust", []);
  emitNativeEvent("searchChanged", {
    context: owner,
    query: "rust",
    completion: null,
    pending: false,
    results: [search("stale")],
  });
  await expect.element(screen.getByRole("option", { name: /stale/u })).not.toBeInTheDocument();
});

test("home offers recent tabs and destinations, growing only as results need space", async () => {
  const onTool = vi.fn();
  const screen = await render(LauncherPanel, { props: { context, destinations, onTool } });
  await reply("", [
    {
      kind: "tab",
      title: "Rust Book",
      detail: "doc.rust-lang.org",
      icon: null,
      action: { type: "ActivateTab", id: "tab-1" },
    },
  ]);
  await expect.element(screen.getByRole("option", { name: /Rust Book/u })).toBeVisible();
  await screen.getByRole("button", { name: "Tasks" }).click();
  expect(onTool).toHaveBeenCalledExactlyOnceWith("tasks");
  await vi.waitFor(() => expect(native.layout).toHaveBeenCalled());
  const home = native.layout.mock.calls.at(-1)![0];

  await screen.getByRole("combobox").fill("rust");
  await reply("rust", [
    search("rust"),
    visit("Rust Book", "https://doc.rust-lang.org/book/"),
    {
      kind: "note",
      title: "Rust notes",
      detail: "Ownership, borrowing and lifetimes",
      icon: null,
      action: { type: "OpenNote", id: "note" },
    },
  ]);
  // Each row names its kind; the list needs no section headings.
  await expect.element(screen.getByText("History", { exact: true })).toBeVisible();
  await expect.element(screen.getByText("Ownership, borrowing and lifetimes")).toBeVisible();
  const row = screen.container.querySelector<HTMLElement>(".row")!;
  expect(row.getBoundingClientRect().height).toBe(44);
  await vi.waitFor(() => {
    const height = native.layout.mock.calls.at(-1)![0].height;
    expect(height).toBeGreaterThan(home.height ?? 0);
    if (IS_WINDOWS) expect(screen.container.querySelector(".launcher.entering")).toBeNull();
  });
  // The action capsule names what Enter will do to the selected row.
  expect(screen.container.querySelector(".primary")?.textContent).toContain("Search");
});

test("a bookmark names itself and keeps the place native gave it ahead of a visit", async () => {
  const screen = await render(LauncherPanel, { props: { context, destinations } });
  await screen.getByRole("combobox").fill("rust");
  await reply("rust", [
    search("rust"),
    { ...visit("Rust Book", "https://doc.rust-lang.org/book/"), kind: "bookmark" },
    visit("Rust Blog", "https://blog.rust-lang.org/"),
  ]);
  await expect.element(screen.getByText("Bookmark", { exact: true })).toBeVisible();
  const titles = [...screen.container.querySelectorAll(".row .title")].map((el) => el.textContent);
  expect(titles).toEqual(["rust", "Rust Book", "Rust Blog"]);
  const star = screen.container.querySelectorAll(".row")[1]!.querySelector(".glyph svg");
  const globe = screen.container.querySelectorAll(".row")[2]!.querySelector(".glyph svg");
  expect(star).not.toBeNull();
  expect(star!.innerHTML).not.toBe(globe!.innerHTML);
});

test("renders as two glass objects where native draws the material", async () => {
  document.documentElement.dataset.material = "liquid_glass";
  await page.viewport(720, 460);
  document.body.style.cssText =
    "margin:0;background:linear-gradient(135deg,#1c2340 0%,#4a4f7a 38%,#23263d 60%,#7a6a8e 100%)";
  const screen = await render(LauncherPanel, { props: { context, destinations } });
  await reply("", [
    {
      kind: "tab",
      title: "Download VPN | Proton VPN",
      detail: "protonvpn.com",
      icon: null,
      action: { type: "ActivateTab", id: "tab-1" },
    },
    {
      kind: "tab",
      title: "Telegram Desktop",
      detail: "desktop.telegram.org",
      icon: null,
      action: { type: "ActivateTab", id: "tab-2" },
    },
    {
      kind: "tab",
      title: "Terax - Terminal-first AI-native dev workspace",
      detail: "terax.app",
      icon: null,
      action: { type: "ActivateTab", id: "tab-3" },
    },
  ]);
  for (const theme of ["dark", "light"]) {
    document.documentElement.dataset.theme = theme;
    await new Promise((done) => setTimeout(done, 320));
    glass(native.layout.mock.calls.at(-1)![0]);
    await page.screenshot({ path: `../../../../../target/search-launcher-home-${theme}.png` });
  }
  document.documentElement.dataset.theme = "dark";
  await screen.getByRole("combobox").fill("rust");
  await reply("rust", [
    search("rust"),
    visit("Rust Book", "https://doc.rust-lang.org/book/"),
    {
      kind: "note",
      title: "Rust notes",
      detail: "Ownership, borrowing and lifetimes",
      icon: null,
      action: { type: "OpenNote", id: "note" },
    },
    {
      kind: "command",
      title: "Reopen Closed Tab",
      detail: "CmdOrCtrl+Shift+T",
      icon: null,
      action: { type: "RunCommand", id: "tab.reopen" },
    },
  ]);
  await new Promise((done) => setTimeout(done, 320));
  glass(native.layout.mock.calls.at(-1)![0]);
  await page.screenshot({ path: "../../../../../target/search-launcher-dark.png" });
  document.body.style.cssText = "";
});

test("a section that recurs in the list does not break it", async () => {
  const onCapture = vi.fn(async () => null);
  const screen = await render(LauncherPanel, {
    props: {
      context,
      onCapture,
      destinations: [{ kind: "history" as const, label: "History", icon: Note01Icon }],
    },
  });
  await screen.getByRole("combobox").fill("h");
  await reply("h", [
    search("h"),
    {
      kind: "command",
      title: "Theme: Dark",
      detail: "",
      icon: null,
      action: { type: "RunCommand", id: "theme.dark" },
    },
  ]);
  // Commands, then a destination, then the capture row, which is a command.
  await expect.element(screen.getByRole("option", { name: /Theme: Dark/u })).toBeVisible();
  await expect.element(screen.getByRole("option", { name: /^History/u })).toBeVisible();
  await expect.element(screen.getByRole("option", { name: /Add “h” to Tasks/u })).toBeVisible();
});

test("arithmetic is answered in place, and Enter copies the answer", async () => {
  const written: string[] = [];
  Object.defineProperty(navigator, "clipboard", {
    configurable: true,
    value: { writeText: async (text: string) => void written.push(text) },
  });
  document.documentElement.dataset.material = "liquid_glass";
  document.documentElement.dataset.theme = "dark";
  await page.viewport(760, 420);
  document.body.style.cssText =
    "margin:0;background:linear-gradient(135deg,#1c2340 0%,#4a4f7a 38%,#23263d 60%,#7a6a8e 100%)";
  const screen = await render(LauncherPanel, { props: { context, destinations } });
  await screen.getByRole("combobox").fill("1200 * 1.2 + 15%");
  // The answer does not wait for native.
  const answer = screen.getByRole("option", { name: /Calculator/u });
  await expect.element(answer).toHaveTextContent("1,656");
  await reply("1200 * 1.2 + 15%", [search("1200 * 1.2 + 15%")]);
  await new Promise((done) => setTimeout(done, 320));
  glass(native.layout.mock.calls.at(-1)![0]);
  await page.screenshot({ path: "../../../../../target/search-launcher-calculator.png" });
  await userEvent.keyboard("{Enter}");
  await vi.waitFor(() => expect(written).toEqual(["1656"]));
  expect(native.run).not.toHaveBeenCalled();
  await expect.element(screen.getByText("Answer copied")).toBeVisible();
  document.body.style.cssText = "";
});

test("renders as one card where the platform draws a single material", async () => {
  // Windows: Acrylic behind the whole window, corners and rim from DWM.
  document.documentElement.dataset.material = "acrylic";
  document.documentElement.dataset.theme = "dark";
  await page.viewport(680, 360);
  document.body.style.cssText =
    "margin:0;background:linear-gradient(135deg,#1f2a44 0%,#3b4a6b 45%,#202637 100%)";
  const screen = await render(LauncherPanel, { props: { context, destinations } });
  screen.container.style.cssText = "--panel-radius:8px";
  await screen.getByRole("combobox").fill("rust");
  await reply("rust", [
    search("rust"),
    visit("Rust Book", "https://doc.rust-lang.org/book/"),
    {
      kind: "note",
      title: "Rust notes",
      detail: "Ownership, borrowing and lifetimes",
      icon: null,
      action: { type: "OpenNote", id: "note" },
    },
  ]);
  await expect.element(screen.getByRole("option", { name: /Rust Book/u })).toBeVisible();
  const card = screen.container.querySelector<HTMLElement>(".launcher")!;
  // Windows owns the rounded clip in DWM; CSS fills the renderer behind it.
  expect(getComputedStyle(card).borderTopLeftRadius).toBe(IS_WINDOWS ? "0px" : "8px");
  await new Promise((done) => setTimeout(done, 300));
  await page.screenshot({ path: "../../../../../target/search-launcher-windows.png" });
  document.body.style.cssText = "";
});

test("a destination is handed to the browser", async () => {
  const onTool = vi.fn();
  const screen = await render(LauncherPanel, { props: { context, destinations, onTool } });
  await screen.getByRole("combobox").fill("not");
  await screen.getByRole("option", { name: "Notes" }).click();
  expect(onTool).toHaveBeenCalledExactlyOnceWith("notes");
});

test("The primary modifier plus Enter opens behind the current tab and keeps the launcher", async () => {
  const onDismiss = vi.fn();
  const screen = await render(LauncherPanel, { props: { context, destinations, onDismiss } });
  await screen.getByRole("combobox").fill("rust");
  const owner = await reply("rust", [visit("Rust Book", "https://doc.rust-lang.org/book/")]);
  await userEvent.keyboard(`{ArrowDown}{${primary}>}{Enter}{/${primary}}`);
  await vi.waitFor(() =>
    expect(native.run).toHaveBeenCalledExactlyOnceWith(
      { type: "OpenUrl", url: "https://doc.rust-lang.org/book/" },
      owner,
      true,
    ),
  );
  await expect.element(screen.getByText("Opened in a background tab")).toBeVisible();
  expect(onDismiss).not.toHaveBeenCalled();
});

test("in a mini window's launcher the primary modifier plus Enter still opens in front", async () => {
  const screen = await render(LauncherPanel, {
    props: { context: { ...context, mini: true }, destinations },
  });
  await screen.getByRole("combobox").fill("rust");
  const owner = await reply("rust", [visit("Rust Book", "https://doc.rust-lang.org/book/")]);
  await userEvent.keyboard(`{${primary}>}{Enter}{/${primary}}`);
  await vi.waitFor(() =>
    expect(native.run).toHaveBeenCalledExactlyOnceWith(
      { type: "OpenUrl", url: "https://doc.rust-lang.org/book/" },
      owner,
      false,
    ),
  );
  await expect.element(screen.getByText("Opened in a background tab")).not.toBeInTheDocument();
});

test("in a mini window's launcher the primary modifier plus Enter before results waits for them", async () => {
  const screen = await render(LauncherPanel, {
    props: { context: { ...context, mini: true }, destinations },
  });
  await screen.getByRole("combobox").fill("rust");
  await userEvent.keyboard(`{${primary}>}{Enter}{/${primary}}`);
  const owner = await reply("rust", [visit("Rust Book", "https://doc.rust-lang.org/book/")]);
  await vi.waitFor(() =>
    expect(native.run).toHaveBeenCalledExactlyOnceWith(
      { type: "OpenUrl", url: "https://doc.rust-lang.org/book/" },
      owner,
      false,
    ),
  );
});

test("The primary modifier plus K lists what can be done to the selected row", async () => {
  const screen = await render(LauncherPanel, { props: { context, destinations } });
  await screen.getByRole("combobox").fill("rust");
  await reply("rust", [search("rust"), visit("Rust Book", "https://doc.rust-lang.org/book/")]);
  await userEvent.keyboard(`{ArrowDown}{${primary}>}k{/${primary}}`);
  const menu = screen.getByRole("menu");
  await expect.element(menu.getByRole("menuitem", { name: /Open in Background/u })).toBeVisible();
  await expect.element(menu.getByRole("menuitem", { name: /Copy Link/u })).toBeVisible();
  await page.screenshot({ path: "../../../../../target/search-launcher-actions.png" });
  await userEvent.keyboard("{Escape}");
  await expect.element(screen.getByRole("menu")).not.toBeInTheDocument();
  // The field is untouched by closing the sheet.
  await expect.element(screen.getByRole("combobox")).toHaveValue("rust");
});

test("Escape clears what was typed, then puts the launcher away", async () => {
  const onDismiss = vi.fn();
  const screen = await render(LauncherPanel, { props: { context, destinations, onDismiss } });
  await screen.getByRole("combobox").fill("rust");
  await userEvent.keyboard("{Escape}");
  await expect.element(screen.getByRole("combobox")).toHaveValue("");
  expect(onDismiss).not.toHaveBeenCalled();
  await userEvent.keyboard("{Escape}");
  expect(onDismiss).toHaveBeenCalledOnce();
});

test("a launcher reopened a moment later resumes, and a fresh session asks again", async () => {
  const screen = await render(LauncherPanel, { props: { context, destinations } });
  await screen.getByRole("combobox").fill("rust");
  await reply("rust", [search("rust")]);
  await screen.rerender({ context: { ...context, revision: "0000000000000002", visible: false } });
  const calls = native.search.mock.calls.length;
  await screen.rerender({
    context: { ...context, revision: "0000000000000003", session_id: "0000000000000003" },
  });
  await expect.element(screen.getByRole("combobox")).toHaveValue("rust");
  await vi.waitFor(() => expect(native.search.mock.calls.length).toBeGreaterThan(calls));
  expect(native.search.mock.calls.at(-1)![0]).toBe("rust");
});

test("a reopened launcher keeps its home list on the frame it appears", async () => {
  const tab: SearchResult = {
    kind: "tab",
    title: "Rust Book",
    detail: "doc.rust-lang.org",
    icon: null,
    action: { type: "ActivateTab", id: "tab-1" },
  };
  const screen = await render(LauncherPanel, { props: { context, destinations } });
  await reply("", [tab]);
  await expect.element(screen.getByRole("option", { name: /Rust Book/u })).toBeVisible();
  await vi.waitFor(() => expect(native.layout).toHaveBeenCalled());
  const home = native.layout.mock.calls.at(-1)![0].height;
  await screen.rerender({ context: { ...context, revision: "0000000000000002", visible: false } });
  const calls = native.search.mock.calls.length;
  await screen.rerender({
    context: { ...context, revision: "0000000000000003", session_id: "0000000000000003" },
  });
  // The new presentation's request has gone out and nothing has answered yet.
  await vi.waitFor(() => expect(native.search.mock.calls.length).toBeGreaterThan(calls));
  expect(screen.container.querySelectorAll('[role="option"]')).toHaveLength(1);
  expect(native.layout.mock.calls.at(-1)![0].height).toBe(home);
});

test("editing an address asks for that address and never for an empty field first", async () => {
  const screen = await render(LauncherPanel, {
    props: { context: { ...context, visible: false }, destinations },
  });
  // Let the page start listening, so the next presentation binds a controller
  // directly rather than waiting for one at mount.
  await new Promise((done) => setTimeout(done, 50));
  await screen.rerender({
    context: {
      ...context,
      revision: "0000000000000002",
      session_id: "0000000000000002",
      seed: "https://example.com/",
      seed_tab: "tab-1",
    },
  });
  await vi.waitFor(() => expect(native.search).toHaveBeenCalled());
  await new Promise((done) => setTimeout(done, 100));
  expect(native.search.mock.calls.map(([query]) => query)).toEqual(["https://example.com/"]);
  await expect.element(screen.getByRole("combobox")).toHaveValue("https://example.com/");
  const input = screen.getByRole("combobox").element() as HTMLInputElement;
  expect(document.activeElement).toBe(input);
  expect([input.selectionStart, input.selectionEnd]).toEqual([0, input.value.length]);
  await userEvent.keyboard("https://github.com/");
  await expect.element(screen.getByRole("combobox")).toHaveValue("https://github.com/");
});

test("sleeping past the resume deadline clears a query even when its timer never fired", async () => {
  const screen = await render(LauncherPanel, { props: { context, destinations } });
  await screen.getByRole("combobox").fill("private old query");
  await reply("private old query", [search("private old query")]);
  await screen.rerender({ context: { ...context, revision: "0000000000000002", visible: false } });
  // WebView suspension freezes timers, but wall time still advances.
  const now = vi.spyOn(Date, "now").mockReturnValue(Date.now() + 31_000);
  try {
    await screen.rerender({
      context: { ...context, revision: "0000000000000003", session_id: "0000000000000003" },
    });
    await expect.element(screen.getByRole("combobox")).toHaveValue("");
    await vi.waitFor(() => expect(native.search.mock.calls.at(-1)?.[0]).toBe(""));
  } finally {
    now.mockRestore();
  }
});

test("dismissing an unedited address does not carry it into the next launcher session", async () => {
  const screen = await render(LauncherPanel, {
    props: {
      context: {
        ...context,
        seed: "https://example.com/",
        seed_tab: "tab-1",
      },
      destinations,
    },
  });
  await reply("https://example.com/", [visit("Example", "https://example.com/")]);
  await screen.rerender({ context: { ...context, revision: "0000000000000002", visible: false } });
  const calls = native.search.mock.calls.length;
  await screen.rerender({
    context: {
      ...context,
      revision: "0000000000000003",
      session_id: "0000000000000003",
      seed: null,
      seed_tab: null,
    },
  });
  await expect.element(screen.getByRole("combobox")).toHaveValue("");
  await vi.waitFor(() => expect(native.search.mock.calls.length).toBeGreaterThan(calls));
  expect(native.search.mock.calls.at(-1)?.[0]).toBe("");
});

test("an unedited address is not offered as a task", async () => {
  const onCapture = vi.fn(async (text: string) => text);
  const screen = await render(LauncherPanel, {
    props: {
      context: {
        ...context,
        seed: "https://example.com/",
        seed_tab: "tab-1",
      },
      destinations,
      onCapture,
    },
  });
  await vi.waitFor(() => expect(native.search).toHaveBeenCalled());
  await reply("https://example.com/", [visit("Example", "https://example.com/")]);
  // The address is what the launcher opened on, not something typed, so
  // neither its row nor Option+Enter may turn it into a task.
  await expect.element(screen.getByRole("option", { name: /to Tasks/u })).not.toBeInTheDocument();
  await userEvent.keyboard("{Alt>}{Enter}{/Alt}");
  await new Promise((done) => setTimeout(done, 50));
  expect(onCapture).not.toHaveBeenCalled();
});

test("switching profiles clears any resumed query and home list from the previous profile", async () => {
  const tab: SearchResult = {
    kind: "tab",
    title: "Private Tab",
    detail: "private.example",
    icon: null,
    action: { type: "ActivateTab", id: "tab-1" },
  };
  const screen = await render(LauncherPanel, { props: { context, destinations } });
  await reply("", [tab]);
  await expect.element(screen.getByRole("option", { name: /Private Tab/u })).toBeVisible();
  await screen.getByRole("combobox").fill("private query");
  await reply("private query", [search("private query")]);
  await screen.rerender({ context: { ...context, revision: "0000000000000002", visible: false } });
  await screen.rerender({
    context: {
      ...context,
      profile_id: null,
      profile_name: null,
      revision: "0000000000000003",
      session_id: "0000000000000003",
    },
  });
  await expect.element(screen.getByRole("combobox")).toHaveValue("");
  expect(screen.container.querySelectorAll('[role="option"]')).toHaveLength(0);

  await screen.getByRole("combobox").fill("unowned query");
  await screen.rerender({
    context: {
      ...context,
      profile_id: null,
      profile_name: null,
      revision: "0000000000000004",
      visible: false,
    },
  });
  const calls = native.search.mock.calls.length;
  await screen.rerender({
    context: {
      ...context,
      profile_id: "work",
      profile_name: "Work",
      revision: "0000000000000005",
      session_id: "0000000000000005",
    },
  });
  await expect.element(screen.getByRole("combobox")).toHaveValue("");
  await vi.waitFor(() => expect(native.search.mock.calls.length).toBeGreaterThan(calls));
  expect(native.search.mock.calls.at(-1)?.[0]).toBe("");
  expect(screen.container.querySelectorAll('[role="option"]')).toHaveLength(0);
});

test("switching profiles drops a pending capture and search reply from the old presentation", async () => {
  let finishCapture!: (title: string) => void;
  const capture = new Promise<string>((resolve) => {
    finishCapture = resolve;
  });
  const onCapture = vi.fn((_text: string) => capture);
  const screen = await render(LauncherPanel, { props: { context, destinations, onCapture } });
  const input = screen.getByRole("combobox");
  await input.fill("private query");
  await vi.waitFor(() => expect(native.search.mock.calls.at(-1)?.[0]).toBe("private query"));
  const oldRequest = native.search.mock.calls.at(-1)![1];
  await userEvent.keyboard("{Alt>}{Enter}{/Alt}");
  expect(onCapture).toHaveBeenCalledExactlyOnceWith("private query", expect.any(Function));
  await expect.element(screen.getByText("Opening…")).toBeVisible();

  await screen.rerender({
    context: {
      ...context,
      profile_id: "work",
      profile_name: "Work",
      revision: "0000000000000002",
      session_id: "0000000000000002",
    },
  });
  await expect.element(input).toHaveValue("");
  await vi.waitFor(() => expect(native.search.mock.calls.at(-1)?.[0]).toBe(""));
  await expect.element(screen.getByText("Opening…")).not.toBeInTheDocument();

  finishCapture("Private task");
  emitNativeEvent("searchChanged", {
    context: { ...native.context, request_id: oldRequest },
    query: "private query",
    results: [visit("Private result", "https://private.example/")],
    completion: null,
    pending: false,
  });
  await capture;
  await tick();
  await expect.element(screen.getByText("Added “Private task” to Tasks")).not.toBeInTheDocument();
  expect(screen.container.querySelectorAll('[role="option"]')).toHaveLength(0);
});

test("anything typed can be kept as a task, by its row or by Option+Enter", async () => {
  const onCapture = vi.fn(async (text: string) => text.replace(/ tomorrow$/u, ""));
  const screen = await render(LauncherPanel, { props: { context, destinations, onCapture } });
  const input = screen.getByRole("combobox");
  await input.fill("Call the dentist tomorrow");
  await reply("Call the dentist tomorrow", [search("Call the dentist tomorrow")]);
  const row = screen.getByRole("option", { name: /Add “Call the dentist tomorrow” to Tasks/u });
  await expect.element(row).toBeVisible();
  await page.screenshot({ path: "../../../../../target/tasks-qa/launcher-capture.png" });

  await userEvent.keyboard("{Alt>}{Enter}{/Alt}");
  await vi.waitFor(() =>
    expect(onCapture).toHaveBeenCalledWith("Call the dentist tomorrow", expect.any(Function)),
  );
  // The page search the line most often means stayed where it was, untouched.
  expect(native.run).not.toHaveBeenCalled();
  await expect.element(screen.getByText("Added “Call the dentist” to Tasks")).toBeVisible();
});

test("a capture that settles after the line changed leaves the new line alone", async () => {
  let finishCapture!: (title: string) => void;
  const capture = new Promise<string>((resolve) => {
    finishCapture = resolve;
  });
  const onCapture = vi.fn((_text: string) => capture);
  const screen = await render(LauncherPanel, { props: { context, destinations, onCapture } });
  const input = screen.getByRole("combobox");
  await input.fill("call anna");
  await reply("call anna", [search("call anna")]);
  await userEvent.keyboard("{Alt>}{Enter}{/Alt}");
  expect(onCapture).toHaveBeenCalledExactlyOnceWith("call anna", expect.any(Function));

  // The line moves on while the first task is still being saved.
  await input.fill("buy milk");
  await reply("buy milk", [search("buy milk")]);

  await input.fill("call anna");
  await reply("call anna", [search("call anna")]);
  finishCapture("Call Anna");
  await capture;
  await tick();
  // The saved task must not confirm itself over the new line, or mark this
  // presentation finished and throw the new line away when it is dismissed.
  await expect.element(screen.getByText("Added “Call Anna” to Tasks")).not.toBeInTheDocument();
});

test("typing through a selected completion keeps offering it, while Backspace rejects it", async () => {
  const screen = await render(LauncherPanel, { props: { context, destinations } });
  const input = screen.getByRole("combobox");
  const element = input.element() as HTMLInputElement;
  const result = visit("GitHub", "https://github.com/");
  await input.fill("gi");
  await reply("gi", [search("gi"), result], "github.com");
  await vi.waitFor(() => expect(element.value).toBe("github.com"));
  expect([element.selectionStart, element.selectionEnd]).toEqual([2, 10]);
  await userEvent.keyboard("t");
  await reply("git", [search("git"), result], "github.com");
  await vi.waitFor(() => expect(element.value).toBe("github.com"));
  expect([element.selectionStart, element.selectionEnd]).toEqual([3, 10]);
  await userEvent.keyboard("h");
  await reply("gith", [search("gith"), result], "github.com");
  await vi.waitFor(() => expect(element.value).toBe("github.com"));
  expect([element.selectionStart, element.selectionEnd]).toEqual([4, 10]);
  const previous = native.search.mock.calls.at(-1)![1];
  await userEvent.keyboard("{Backspace}");
  await vi.waitFor(() => expect(native.search.mock.calls.at(-1)![1]).not.toBe(previous));
  await reply("gith", [search("gith"), result], "github.com");
  await expect.element(input).toHaveValue("gith");
  expect(native.run).not.toHaveBeenCalled();
});

test("Windows paints one continuous wash while the native clip follows content height", async () => {
  if (!IS_WINDOWS) return;
  document.documentElement.dataset.material = "acrylic";
  await page.viewport(680, 600);
  const screen = await render(LauncherPanel, { props: { context, destinations } });
  await reply("", [visit("GitHub", "https://github.com/")]);
  const launcher = screen.container.querySelector<HTMLElement>(".launcher")!;
  await vi.waitFor(() => expect(native.layout.mock.calls.at(-1)![0].height).toBeGreaterThan(100));
  expect(launcher.getBoundingClientRect().height).toBe(600);
  expect(native.layout.mock.calls.at(-1)![0].height).toBeLessThan(300);
  await screen.getByRole("combobox").fill("rust");
  await reply(
    "rust",
    Array.from({ length: 20 }, (_, i) => visit("Result " + i, "https://example.com/" + i)),
  );
  await vi.waitFor(() => expect(native.layout.mock.calls.at(-1)![0].height).toBe(600));
  const scroll = screen.container.querySelector<HTMLElement>(".scroll")!;
  expect(scroll.scrollHeight).toBeGreaterThan(scroll.clientHeight);
  expect(getComputedStyle(scroll).scrollbarWidth).toBe("none");
  await screen.getByRole("combobox").fill("few");
  await reply("few", [search("few")]);
  await vi.waitFor(() => expect(native.layout.mock.calls.at(-1)![0].height).toBeLessThan(300));
  expect(launcher.getBoundingClientRect().height).toBe(600);
});

test("an Enter that commits a composition does not run the row", async () => {
  const screen = await render(LauncherPanel, { props: { context, destinations } });
  const field = screen.getByRole("combobox");
  const input = field.element() as HTMLInputElement;
  await field.fill("にほんご");
  await reply("にほんご", [search("にほんご")]);
  const asked = native.search.mock.calls.length;
  // WebKit ends the composition before the keydown that committed it, which
  // then reports isComposing false and the IME's keyCode 229.
  input.dispatchEvent(new CompositionEvent("compositionstart", { bubbles: true }));
  input.dispatchEvent(new CompositionEvent("compositionend", { bubbles: true, data: input.value }));
  const commit = new KeyboardEvent("keydown", {
    key: "Enter",
    keyCode: 229,
    bubbles: true,
    cancelable: true,
  });
  input.dispatchEvent(commit);
  expect(commit.keyCode).toBe(229);
  expect(commit.isComposing).toBe(false);
  expect(commit.defaultPrevented).toBe(false);
  await vi.waitFor(() => expect(native.search.mock.calls.length).toBeGreaterThan(asked));
  await reply("にほんご", [search("にほんご")]);
  await new Promise((done) => setTimeout(done, 50));
  expect(native.run).not.toHaveBeenCalled();
  // The next Enter is an ordinary one.
  await userEvent.keyboard("{Enter}");
  await vi.waitFor(() => expect(native.run).toHaveBeenCalledOnce());
});

test("a press anywhere in the launcher but the field leaves the caret in it", async () => {
  const screen = await render(LauncherPanel, { props: { context, destinations } });
  const field = screen.getByRole("combobox");
  const input = field.element();
  await field.fill("zzz");
  await reply("zzz", []);
  await expect.element(screen.getByText("No matching results").first()).toBeVisible();
  for (const target of [".lead", ".empty", "footer"]) {
    await userEvent.click(screen.container.querySelector<HTMLElement>(target)!);
    expect(document.activeElement, target).toBe(input);
  }
});

test("Tab stays in the field, and Return on a focused chip presses the chip", async () => {
  const onTool = vi.fn();
  const screen = await render(LauncherPanel, { props: { context, destinations, onTool } });
  const input = screen.getByRole("combobox").element() as HTMLInputElement;
  input.focus();
  await userEvent.tab();
  expect(document.activeElement).toBe(input);
  (screen.getByRole("button", { name: "Tasks" }).element() as HTMLElement).focus();
  await userEvent.keyboard("{Enter}");
  expect(onTool).toHaveBeenCalledExactlyOnceWith("tasks");
  expect(native.run).not.toHaveBeenCalled();
});

test("the field names the actions sheet while it is open, and results are announced", async () => {
  const screen = await render(LauncherPanel, { props: { context, destinations } });
  const field = screen.getByRole("combobox");
  const input = field.element();
  await field.fill("rust");
  await reply("rust", [search("rust"), visit("Rust Book", "https://doc.rust-lang.org/book/")]);
  await expect.element(screen.getByRole("status")).toHaveTextContent("Results: 2");
  expect(input.getAttribute("aria-haspopup")).toBe("listbox");

  await userEvent.keyboard(`{ArrowDown}{${primary}>}k{/${primary}}`);
  const menu = screen.getByRole("menu");
  await expect.element(menu).toBeVisible();
  const items = [...menu.element().querySelectorAll('[role="menuitem"]')];
  expect(input.getAttribute("aria-haspopup")).toBe("menu");
  expect(input.getAttribute("aria-controls")).toBe(menu.element().id);
  expect(input.getAttribute("aria-expanded")).toBe("true");
  await vi.waitFor(() => expect(input.getAttribute("aria-activedescendant")).toBe(items[0]!.id));
  await userEvent.keyboard("{ArrowDown}");
  await vi.waitFor(() => expect(input.getAttribute("aria-activedescendant")).toBe(items[1]!.id));

  await userEvent.keyboard("{Escape}");
  await expect.element(screen.getByRole("menu")).not.toBeInTheDocument();
  expect(input.getAttribute("aria-haspopup")).toBe("listbox");
  expect(input.getAttribute("aria-controls")).toBe("launcher-results");
  expect(input.getAttribute("aria-activedescendant")).toBe("launcher-results-option-1");

  await field.fill("zzz");
  await reply("zzz", []);
  await expect.element(screen.getByRole("status")).toHaveTextContent("No matching results");
});

test("a list moving under a resting pointer does not move the selection", async () => {
  const screen = await render(LauncherPanel, { props: { context, destinations } });
  await screen.getByRole("combobox").fill("rust");
  await reply("rust", [
    search("rust"),
    visit("Rust Book", "https://doc.rust-lang.org/book/"),
    visit("Rust Blog", "https://blog.rust-lang.org/"),
  ]);
  const rows = [...screen.container.querySelectorAll<HTMLElement>('[role="option"]')];
  const move = (row: HTMLElement, screenX: number, screenY: number) =>
    row.dispatchEvent(new PointerEvent("pointermove", { bubbles: true, screenX, screenY }));
  move(rows[1]!, 411, 233);
  await vi.waitFor(() => expect(rows[1]!.getAttribute("aria-selected")).toBe("true"));
  // The browser repeats the last move when content shifts under the pointer.
  move(rows[2]!, 411, 233);
  await new Promise((done) => setTimeout(done, 30));
  expect(rows[1]!.getAttribute("aria-selected")).toBe("true");
  expect(rows[2]!.getAttribute("aria-selected")).toBe("false");
  move(rows[2]!, 415, 233);
  await vi.waitFor(() => expect(rows[2]!.getAttribute("aria-selected")).toBe("true"));
});

test("the sheet stops where a short display lets the window stop", async () => {
  const available = vi.spyOn(window.screen, "availHeight", "get").mockReturnValue(400);
  try {
    document.documentElement.dataset.material = "liquid_glass";
    await page.viewport(760, 700);
    const screen = await render(LauncherPanel, { props: { context, destinations } });
    await screen.getByRole("combobox").fill("rust");
    await reply(
      "rust",
      Array.from({ length: 20 }, (_, i) => visit("Result " + i, "https://example.com/" + i)),
    );
    // The display's 400 less a margin of 24 above and below.
    await vi.waitFor(() => expect(native.layout.mock.calls.at(-1)![0].height).toBe(352));
    const layout = native.layout.mock.calls.at(-1)![0];
    // Room is left under the sheet for the glass's shadow.
    expect((layout.sheet!.y ?? 0) + (layout.sheet!.height ?? 0)).toBeLessThanOrEqual(352 - 40);
  } finally {
    available.mockRestore();
  }
});

test("a completion the hidden current-page row offered is not put in the field", async () => {
  // Editing a page's address hides that page's own row, but native still
  // completes a host from it. The field would then read a destination the
  // list cannot open, and Enter would run the first row instead.
  const screen = await render(LauncherPanel, {
    props: {
      context: { ...context, seed: "https://notion.so/", seed_tab: "tab-1" },
      destinations,
    },
  });
  const input = screen.getByRole("combobox");
  await input.fill("not");
  const owner = await reply(
    "not",
    [
      search("not"),
      {
        kind: "tab",
        title: "Notion",
        detail: "notion.so",
        icon: null,
        action: { type: "ActivateTab", id: "tab-1" },
      },
    ],
    "notion.so",
  );
  // Nothing on screen leads to notion.so, so the field must not read it.
  await expect.element(input).toHaveValue("not");
  await userEvent.keyboard("{Enter}");
  await vi.waitFor(() =>
    expect(native.run).toHaveBeenCalledExactlyOnceWith(search("not").action, owner, false),
  );
});

test("launcher exposes the prefix shortcut and clears it with empty Backspace", async () => {
  await preferences.init();
  const screen = await render(LauncherPanel, { props: { context, destinations } });
  const field = screen.getByRole("combobox");
  await userEvent.fill(field, "yt ");
  await expect.element(screen.getByRole("combobox", { name: "Search YouTube" })).toBeVisible();
  expect(screen.container.querySelector("[data-shortcut='youtube']")).not.toBeNull();
  await userEvent.keyboard("{Backspace}");
  await expect.element(field).toHaveValue("");
  expect(screen.container.querySelector("[data-shortcut]")).toBeNull();
});

test("a run that settles after the line changed does not finish the new line", async () => {
  let finishRun!: (admission: { accepted: boolean; operation_id: null }) => void;
  const run = new Promise<{ accepted: boolean; operation_id: null }>((resolve) => {
    finishRun = resolve;
  });
  native.run.mockImplementationOnce(() => run);
  const screen = await render(LauncherPanel, { props: { context, destinations } });
  const input = screen.getByRole("combobox");
  await input.fill("first");
  await reply("first", [search("first")]);
  await userEvent.keyboard("{Enter}");
  await vi.waitFor(() => expect(native.run).toHaveBeenCalledTimes(1));

  // The line moves on while the first action is still being carried out.
  await input.fill("second");
  await reply("second", [search("second")]);
  finishRun({ accepted: true, operation_id: null });
  await run;
  await tick();

  await screen.rerender({ context: { ...context, revision: "0000000000000002", visible: false } });
  await screen.rerender({
    context: { ...context, revision: "0000000000000003", session_id: "0000000000000003" },
  });
  // The action finished, but it was not this line's, so this line still resumes.
  await expect.element(input).toHaveValue("second");
});

test("a run refused after the line changed does not fail the new line", async () => {
  let finishRun!: (admission: { accepted: boolean; operation_id: null }) => void;
  const run = new Promise<{ accepted: boolean; operation_id: null }>((resolve) => {
    finishRun = resolve;
  });
  native.run.mockImplementationOnce(() => run);
  const screen = await render(LauncherPanel, { props: { context, destinations } });
  const input = screen.getByRole("combobox");
  await input.fill("first");
  await reply("first", [search("first")]);
  await userEvent.keyboard("{Enter}");
  await vi.waitFor(() => expect(native.run).toHaveBeenCalledTimes(1));

  await input.fill("second");
  await reply("second", [search("second")]);
  await input.fill("first");
  await reply("first", [search("first")]);
  finishRun({ accepted: false, operation_id: null });
  await run;
  await tick();
  // Its refusal belongs to words that are gone, not to the line that replaced them.
  await expect
    .element(screen.getByText("That action could not be completed. Please try again."))
    .not.toBeInTheDocument();
});

test("Enter runs the destination row it shows before the answer arrives", async () => {
  const onTool = vi.fn();
  const screen = await render(LauncherPanel, { props: { context, destinations, onTool } });
  const input = screen.getByRole("combobox");
  await reply("", []);
  await input.fill("notes");
  // Nothing native has answered yet, so the destination is the row on screen.
  await expect
    .element(screen.getByRole("option", { name: /Notes/u }))
    .toHaveAttribute("aria-selected", "true");
  await userEvent.keyboard("{Enter}");
  expect(onTool).toHaveBeenCalledExactlyOnceWith("notes");
  // The answer that lands afterwards must not run a different row.
  await reply("notes", [search("notes")]);
  await tick();
  expect(native.run).not.toHaveBeenCalled();
});

test("Enter keeps the line as a task from the capture row before the answer arrives", async () => {
  const onCapture = vi.fn(async (text: string) => text);
  const screen = await render(LauncherPanel, { props: { context, destinations, onCapture } });
  const input = screen.getByRole("combobox");
  await reply("", []);
  await input.fill("call anna");
  await expect
    .element(screen.getByRole("option", { name: /call anna/u }))
    .toHaveAttribute("aria-selected", "true");
  await userEvent.keyboard("{Enter}");
  await vi.waitFor(() =>
    expect(onCapture).toHaveBeenCalledExactlyOnceWith("call anna", expect.any(Function)),
  );
  await reply("call anna", [search("call anna")]);
  await tick();
  expect(native.run).not.toHaveBeenCalled();
});
