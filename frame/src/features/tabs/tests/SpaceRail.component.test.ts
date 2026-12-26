import { afterEach, expect, test, vi } from "vitest";
import { page, userEvent } from "vitest/browser";
import { render } from "vitest-browser-svelte";
import "$styles/global.css";
import type { SidebarNodeView, TabView } from "$shared/ipc/bindings";
import { emitNativeEvent } from "$shared/testing/native-events";
import { revision, spaceFixture, tabFixture } from "$shared/testing/fixtures";
import { tabs } from "$domain/tabs";
import { IS_MAC } from "$shared/platform";
import { uiCommands } from "$domain/ui-commands";
import { surface } from "$domain/surface";
import * as sidebar from "$session/sidebar-mode.svelte";
import * as notices from "$session/notice.svelte";
import TabRail from "../components/TabRail.svelte";
import * as requests from "../lib/space-requests.svelte";

const switched = vi.hoisted((): string[] => []);
const openTab = vi.hoisted(() => vi.fn());
const closeTab = vi.hoisted(() => vi.fn());
const runCommand = vi.hoisted(() => vi.fn());
const acknowledge = vi.hoisted(() => vi.fn());

vi.mock("$shared/ipc/bindings", async () => {
  const { mockBindings } = await import("$shared/testing/bindings");
  const ok = async () => ({ accepted: true, operation_id: null });
  return mockBindings({
    tabsBootstrap: async () => {},
    tabsOpen: openTab.mockImplementation(ok),
    tabsClose: closeTab.mockImplementation(ok),
    runCommand: runCommand.mockImplementation(ok),
    operationStatus: async (operation_id) => ({
      state: "processed",
      disposition: { operation_id, outcome: "no_op", reason: "state_unchanged" },
    }),
    operationAcknowledge: acknowledge.mockResolvedValue(true),
    sidebarSetHidden: async () => {},
    sidebarPeek: async () => {},
    sidebarSetWidth: async () => {},
    settingSet: ok,
    settingGet: async () => null,
    spacesStep: ok,
    spacesSwitch: async (id: string) => {
      switched.push(id);
      return { accepted: true, operation_id: null };
    },
    keymapEntries: async () => [],
  });
});

afterEach(() => {
  openTab.mockClear();
  closeTab.mockClear();
  runCommand.mockClear();
  acknowledge.mockClear();
  notices.dismiss(notices.notice()?.id ?? 0);
  switched.length = 0;
  sidebar.setMode("default");
  tabs.dispose();
  uiCommands.dispose();
  surface.dispose();
  requests.take();
});

let projection = 7;

async function rail(
  options: { open?: TabView[]; nodes?: SidebarNodeView[]; closable?: Set<string> } = {},
) {
  await page.viewport(420, 700);
  await tabs.init();
  await uiCommands.init();
  const open = options.open ?? [tabFixture({ id: "a", title: "Alpha" })];
  emitNativeEvent("itemsChanged", {
    projection_revision: revision((projection += 1)),
    profile: { id: "p", name: "Personal", kind: "default" },
    spaces: [spaceFixture("home", "Home"), spaceFixture("studio", "Studio")],
    active_space_id: "home",
    nodes: options.nodes ?? [
      { id: "a", parent_id: null, section: "today", kind: { type: "tab", tab_id: "a" } },
    ],
    tabs: open,
    active: open.at(-1)?.id ?? null,
    split_group: null,
  });
  sidebar.setMode("compact");
  return render(TabRail, { entries: open, closable: options.closable, onSelect: () => {} });
}

function undo(
  screen: Awaited<ReturnType<typeof rail>>,
  selector = "[data-zephium-tab-id] .rail-item",
) {
  const target = screen.container.querySelector<HTMLButtonElement>(selector)!;
  target.focus();
  return target.dispatchEvent(
    new KeyboardEvent("keydown", {
      key: "z",
      metaKey: IS_MAC,
      ctrlKey: !IS_MAC,
      cancelable: true,
      bubbles: true,
    }),
  );
}

test("Undo still reports a refusal after switching to the tab's space", async () => {
  const screen = await rail();
  runCommand.mockImplementationOnce(async () => {
    emitNativeEvent("itemsChanged", {
      projection_revision: revision((projection += 1)),
      profile: { id: "p", name: "Personal", kind: "default" },
      spaces: [spaceFixture("home", "Home"), spaceFixture("studio", "Studio")],
      active_space_id: "studio",
      nodes: [],
      tabs: [],
      active: null,
      split_group: null,
    });
    return { accepted: false, operation_id: null };
  });
  expect(undo(screen)).toBe(false);
  await expect.poll(() => notices.notice()?.text).toBe("Couldn’t confirm the tab reopened");
  expect(tabs.activeSpaceId()).toBe("studio");
});

test.each(["transport", "rejected"])(
  "Undo reports a %s failure once from a focused tab",
  async (failure) => {
    const screen = await rail();
    if (failure === "transport") runCommand.mockRejectedValueOnce(new Error("unavailable"));
    else runCommand.mockResolvedValueOnce({ accepted: false, operation_id: null });
    expect(undo(screen, ".rail-new")).toBe(true);
    expect(undo(screen)).toBe(false);
    await expect.poll(() => notices.notice()?.text).toBe("Couldn’t confirm the tab reopened");
    expect(runCommand).toHaveBeenCalledExactlyOnceWith("tab.reopen");
    expect(tabs.tabs().map((tab) => tab.id)).toEqual(["a"]);
  },
);

test.each([
  { button: ".rail-item", operation_id: "00000000000000ef" },
  { button: ".rail-close", operation_id: "00000000000000f0" },
])("Undo from $button stays silent for an empty history", async ({ button, operation_id }) => {
  const screen = await rail({ closable: new Set(["a"]) });
  runCommand.mockResolvedValueOnce({ accepted: true, operation_id });
  expect(undo(screen, `[data-zephium-tab-id] ${button}`)).toBe(false);
  await vi.waitFor(() => expect(acknowledge).toHaveBeenCalledWith(operation_id));
  expect(runCommand).toHaveBeenCalledExactlyOnceWith("tab.reopen");
  expect(closeTab).not.toHaveBeenCalled();
  expect(notices.notice()).toBeNull();
});

test("the spaces button leads the rail and the new tab button follows the last tab", async () => {
  const screen = await rail();
  const buttons = [...screen.container.querySelectorAll<HTMLElement>(".rail-item")];
  expect(buttons[0]!.classList.contains("rail-spaces")).toBe(true);
  expect(buttons.at(-1)!.classList.contains("rail-new")).toBe(true);
  expect(screen.container.querySelectorAll(".rail-new")).toHaveLength(1);
  // The rail's list ends with the new-tab row, after the one tab.
  const rows = [...screen.container.querySelectorAll(".rail-list > li")];
  expect(rows.at(-1)!.querySelector(".rail-new")).not.toBeNull();
  expect(rows).toHaveLength(2);
});

test("middle-click opens a tab below the compact rail without activating its controls", async () => {
  const screen = await rail();
  screen.container.style.cssText = "display:flex;flex-direction:column;block-size:480px";
  const background = screen.container.querySelector<HTMLElement>(".rail-scroller")!;
  await userEvent.click(background, {
    button: "middle",
    position: { x: 24, y: background.clientHeight - 20 },
  });
  expect(openTab).toHaveBeenCalledOnce();
  await userEvent.click(screen.getByRole("button", { name: "New tab" }), { button: "middle" });
  expect(openTab).toHaveBeenCalledOnce();
});

test("the rail offers a close only where the expanded list does", async () => {
  const open = [
    tabFixture({ id: "pin", title: "Pinned" }),
    tabFixture({ id: "a", title: "Alpha" }),
  ];
  const nodes: SidebarNodeView[] = [
    { id: "pin", parent_id: null, section: "pinned", kind: { type: "tab", tab_id: "pin" } },
    { id: "a", parent_id: null, section: "today", kind: { type: "tab", tab_id: "a" } },
  ];
  // What the expanded list shows a close button for: Today tabs, never pinned ones.
  const screen = await rail({ open, nodes, closable: new Set(["a"]) });
  const row = (id: string) =>
    screen.container.querySelector<HTMLElement>(`[data-zephium-tab-id="${id}"]`)!;
  const pick = (id: string) => row(id).querySelector<HTMLElement>(".rail-item")!;

  // A pinned tab has no close in the list, so the rail draws none either,
  // and a middle click leaves it alone.
  expect(row("pin").querySelector(".rail-close")).toBeNull();
  await userEvent.click(pick("pin"), { button: "middle" });
  expect(closeTab).not.toHaveBeenCalled();

  // A Today tab keeps both, and they agree.
  expect(row("a").querySelector(".rail-close")).not.toBeNull();
  await userEvent.click(pick("a"), { button: "middle" });
  expect(closeTab).toHaveBeenCalledExactlyOnceWith("a");
});

test("a lone new tab allows Undo but cannot be closed from the rail", async () => {
  const open = [tabFixture({ id: "new", title: "New Tab", url: null })];
  const nodes: SidebarNodeView[] = [
    { id: "new", parent_id: null, section: "today", kind: { type: "tab", tab_id: "new" } },
  ];
  // Native keeps the window's one untouched New Tab, so the list offers no
  // close for it; the rail must not close it either.
  const screen = await rail({ open, nodes, closable: new Set(["new"]) });
  const row = screen.container.querySelector<HTMLElement>('[data-zephium-tab-id="new"]')!;
  expect(row.querySelector(".rail-close")).toBeNull();
  const item = row.querySelector<HTMLButtonElement>(".rail-item")!;
  expect(item.getAttribute("aria-current")).toBe("page");
  await userEvent.click(item, { button: "middle" });
  expect(closeTab).not.toHaveBeenCalled();

  const operation_id = "00000000000000f1";
  runCommand.mockResolvedValueOnce({ accepted: true, operation_id });
  expect(undo(screen)).toBe(false);
  await vi.waitFor(() => expect(acknowledge).toHaveBeenCalledWith(operation_id));
  expect(runCommand).toHaveBeenCalledExactlyOnceWith("tab.reopen");
});

test("the spaces button opens a stack beside the rail and switching happens there", async () => {
  const screen = await rail();
  expect(screen.container.querySelector(".rail-spaces .space-glyph")).toBeNull();
  await screen.getByRole("button", { name: "Spaces — Home" }).click();
  expect(sidebar.isCompact()).toBe(true);
  expect(requests.pending()).toBeNull();
  await screen.getByRole("menuitem", { name: "Studio" }).click();
  expect(switched).toEqual(["studio"]);
  expect(sidebar.isCompact()).toBe(true);
});

test("New Space and Edit from the stack open the column in place", async () => {
  const screen = await rail();
  await screen.getByRole("button", { name: "Spaces — Home" }).click();
  await screen.getByRole("menuitem", { name: "New Space" }).click();
  expect(requests.pending()?.kind).toBe("new");
  expect(sidebar.isCompact()).toBe(false);
});

test("the full flow opens the column in place and hands the rail back when it is done", async () => {
  await rail();
  expect(sidebar.isCompact()).toBe(true);
  requests.openInColumn("list");
  expect(sidebar.isCompact()).toBe(false);
  const asked = requests.pending();
  expect(asked?.kind).toBe("list");
  // The flow dismissing is what releases the column.
  asked?.release?.();
  expect(sidebar.isCompact()).toBe(true);
});

test("New Space from the menu bar asks for it in the column, not in a panel beside the rail", async () => {
  await rail();
  emitNativeEvent("uiCommand", "space.new");
  await vi.waitFor(() => expect(requests.pending()?.kind).toBe("new"));
  expect(sidebar.isCompact()).toBe(false);
});
