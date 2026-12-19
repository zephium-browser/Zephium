import { afterEach, expect, test, vi } from "vitest";
import { page } from "vitest/browser";
import { render } from "vitest-browser-svelte";
import { flushSync } from "svelte";
import "$styles/global.css";
import type { ItemsState, SidebarNodeView, TabView } from "$shared/ipc/bindings";
import { emitNativeEvent } from "$shared/testing/native-events";
import { revision, spaceFixture, tabFixture } from "$shared/testing/fixtures";
import { dismiss, notice, show } from "$session/notice.svelte";
import { tabs } from "$domain/tabs";
import TabList from "../components/TabList.svelte";
import SidebarBody from "../components/SidebarBody.svelte";
import { loadSelectionBar } from "../components/selection-view";
import { sidebarTree } from "../lib/sidebar-model";

const native = vi.hoisted(() => ({
  activate: vi.fn(async (_id: string) => ({ accepted: true, operation_id: null })),
  close: vi.fn(async (_id: string) => ({ accepted: true, operation_id: null })),
  essential: vi.fn(async (_id: string, _essential: boolean, _before: string | null) => ({
    accepted: true,
    operation_id: null,
  })),
  mute: vi.fn(async (_id: string, _muted: boolean) => ({ accepted: true, operation_id: null })),
  move: vi.fn(async (_id: string, _space: string) => ({ accepted: true, operation_id: null })),
}));

vi.mock("$shared/platform", () => ({ IS_MAC: false, IS_WINDOWS: true }));
vi.mock("$shared/ipc/bindings", async () => {
  const { mockBindings } = await import("$shared/testing/bindings");
  return mockBindings({
    tabsBootstrap: async () => {},
    tabsActivate: native.activate,
    tabsClose: native.close,
    tabsSetEssential: native.essential,
    tabSetMuted: native.mute,
    spacesMoveTab: native.move,
    tabDragOver: async () => {},
    swipeRegion: async () => false,
  });
});
vi.mock("../components/selection-view", async (original) => {
  const view = await original<typeof import("../components/selection-view")>();
  return { loadSelectionBar: vi.fn(view.loadSelectionBar) };
});

afterEach(() => {
  tabs.dispose();
  const current = notice();
  if (current) dismiss(current.id);
  vi.mocked(loadSelectionBar).mockReset();
  vi.clearAllMocks();
});

let sequence = 1000;
const open = ["a", "b", "c", "d"].map((id) =>
  tabFixture({
    id,
    title: `Tab ${id}`,
    ...(id === "a" || id === "b" ? { audio: { muted: false, can_mute: true } } : {}),
  }),
);

async function list(
  options: {
    section?: "today" | "pinned";
    nodes?: SidebarNodeView[];
    all?: TabView[];
    split?: string[];
    splitting?: boolean;
    standalone?: boolean;
  } = {},
) {
  await page.viewport(300, 500);
  await tabs.init();
  const section = options.section ?? "today";
  const all = (options.all ?? open).map((tab) => ({
    ...tab,
    projection_revision: revision(++sequence),
  }));
  const nodes: SidebarNodeView[] =
    options.nodes ??
    all.map((tab) => ({
      id: tab.id,
      parent_id: null,
      section,
      kind: { type: "tab", tab_id: tab.id },
    }));
  const snapshot: ItemsState = {
    projection_revision: revision(++sequence),
    profile: null,
    spaces: [spaceFixture("home", "Home"), spaceFixture("work", "Work")],
    active_space_id: "home",
    nodes,
    tabs: all,
    active: "a",
    split_group: options.split ? { members: options.split } : null,
  };
  flushSync(() => emitNativeEvent("itemsChanged", snapshot));
  const tree = sidebarTree(nodes, all);
  const props = {
    entries: tree[section],
    section,
    label: "Open tabs",
    splitting: options.splitting ?? false,
    onSelect: tabs.activate,
  };
  const screen = options.standalone
    ? await render(TabList, props)
    : await render(SidebarBody, {
        pinned: tree.pinned,
        today: tree.today,
        splitting: props.splitting,
        onSelect: props.onSelect,
      });
  const row = (id: string) =>
    screen.container.querySelector<HTMLElement>(`[data-zephium-tab-id="${id}"]`)!;
  const button = (id: string) => row(id).querySelector<HTMLButtonElement>(".tab-open")!;
  const click = (id: string, modifiers: MouseEventInit = {}) => {
    button(id).dispatchEvent(new MouseEvent("click", { bubbles: true, ...modifiers }));
    flushSync();
  };
  const selected = () =>
    [...screen.container.querySelectorAll<HTMLElement>('[data-multi-selected="true"]')].map(
      (element) => element.dataset.zephiumTabId,
    );
  const publish = (overrides: Partial<ItemsState>) => {
    const changed = overrides.tabs?.map((tab) => ({
      ...tab,
      projection_revision: revision(++sequence),
    }));
    flushSync(() =>
      emitNativeEvent("itemsChanged", {
        ...snapshot,
        ...overrides,
        ...(changed ? { tabs: changed } : {}),
        projection_revision: revision(++sequence),
      }),
    );
  };
  return { screen, row, button, click, selected, publish, snapshot };
}

test("Ctrl-click includes the active tab, toggles, and never activates on Windows", async () => {
  const { click, selected, screen, button } = await list();
  expect(screen.container.querySelector(".selection-bar")).toBeNull();
  expect(screen.container.querySelector(".tab-open[aria-pressed]")).toBeNull();
  click("b", { ctrlKey: true });
  expect(selected()).toEqual(["a", "b"]);
  expect(button("a").getAttribute("aria-current")).toBe("page");
  expect(button("a").getAttribute("aria-pressed")).toBe("true");
  expect(button("b").getAttribute("aria-pressed")).toBe("true");
  expect(button("c").getAttribute("aria-pressed")).toBe("false");
  expect(screen.container.textContent).toContain("2 tabs selected");
  click("b", { ctrlKey: true });
  expect(selected()).toEqual(["a"]);
  expect(screen.container.querySelector(".tab-open[aria-pressed]")).toBeNull();
  expect(screen.container.querySelector(".selection-bar")).toBeNull();
  expect(native.activate).not.toHaveBeenCalled();
});

test("Meta-click does not toggle on Windows", async () => {
  const { click, selected } = await list();
  click("b", { metaKey: true });
  expect(selected()).toEqual([]);
  expect(native.activate).toHaveBeenCalledExactlyOnceWith("b");
});

test("Ctrl-click seeds the active tab only when it has a selectable row", async () => {
  const nodes: SidebarNodeView[] = open.map((tab) => ({
    id: tab.id,
    parent_id: null,
    section: tab.id === "a" ? "favorites" : "today",
    kind: { type: "tab", tab_id: tab.id },
  }));
  const { click, selected, screen } = await list({ nodes });
  click("b", { ctrlKey: true });
  expect(selected()).toEqual(["b"]);
  expect(screen.container.querySelector(".selection-bar")).toBeNull();
  click("c", { ctrlKey: true });
  expect(selected()).toEqual(["b", "c"]);
  await screen.getByRole("button", { name: "Close selected tabs" }).click();
  await expect.poll(() => native.close.mock.calls).toEqual([["b"], ["c"]]);
});

test("lists without selection retain activation for modifier clicks", async () => {
  const { click, selected, screen } = await list({ standalone: true });
  click("b", { ctrlKey: true });
  click("c", { shiftKey: true });
  expect(selected()).toEqual([]);
  expect(screen.container.querySelector(".tab-open[aria-pressed]")).toBeNull();
  expect(screen.container.querySelector(".selection-bar")).toBeNull();
  expect(native.activate.mock.calls).toEqual([["b"], ["c"]]);
});

test("Shift ranges use the last plain or toggled anchor; a plain click clears and activates", async () => {
  const { click, selected, screen } = await list();
  click("b");
  click("d", { shiftKey: true });
  expect(selected()).toEqual(["b", "c", "d"]);
  expect(native.activate).toHaveBeenCalledExactlyOnceWith("b");
  click("c", { shiftKey: true });
  expect(selected()).toEqual(["b", "c"]);
  click("a");
  expect(selected()).toEqual([]);
  expect(screen.container.querySelector(".selection-bar")).toBeNull();
  expect(native.activate).toHaveBeenLastCalledWith("a");
});

test("Escape clears selection even when the sidebar has lost focus", async () => {
  const { click, selected } = await list();
  click("b", { ctrlKey: true });
  const composing = new KeyboardEvent("keydown", {
    key: "Escape",
    keyCode: 229,
    bubbles: true,
    cancelable: true,
  });
  window.dispatchEvent(composing);
  flushSync();
  expect(composing.defaultPrevented).toBe(false);
  expect(selected()).toEqual(["a", "b"]);
  window.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", bubbles: true }));
  flushSync();
  expect(selected()).toEqual([]);
});

test("Shift ranges span pinned and ordinary rows in both directions", async () => {
  const nodes: SidebarNodeView[] = ["a", "b", "c", "d"].map((id, index) => ({
    id,
    parent_id: null,
    section: index < 2 ? "pinned" : "today",
    kind: { type: "tab", tab_id: id },
  }));
  const { click, selected } = await list({ nodes });
  click("b");
  click("d", { shiftKey: true });
  expect(selected()).toEqual(["b", "c", "d"]);
  click("c");
  click("a", { shiftKey: true });
  expect(selected()).toEqual(["a", "b", "c"]);
});

test("Escape dismisses the open space panel before clearing the tab selection", async () => {
  const { click, selected, screen } = await list();
  click("b", { ctrlKey: true });
  const chip = screen.getByRole("button", { name: "Spaces — Home" });
  await chip.click();
  await expect.element(chip).toHaveAttribute("aria-expanded", "true");
  window.dispatchEvent(
    new KeyboardEvent("keydown", { key: "Escape", bubbles: true, cancelable: true }),
  );
  flushSync();
  await expect.element(chip).toHaveAttribute("aria-expanded", "false");
  expect(selected()).toEqual(["a", "b"]);
  window.dispatchEvent(
    new KeyboardEvent("keydown", { key: "Escape", bubbles: true, cancelable: true }),
  );
  flushSync();
  expect(selected()).toEqual([]);
});

test("Close settles a command for every selected ID", async () => {
  const { click, screen } = await list();
  click("c", { shiftKey: true });
  await screen.getByRole("button", { name: "Close selected tabs" }).click();
  await expect.poll(() => native.close.mock.calls).toEqual([["a"], ["b"], ["c"]]);
  expect(native.activate).not.toHaveBeenCalled();
});

test("Close skips pinned rows while Ctrl-click can seed across sections", async () => {
  const nodes: SidebarNodeView[] = open.map((tab) => ({
    id: tab.id,
    parent_id: null,
    section: tab.id === "a" ? "pinned" : "today",
    kind: { type: "tab", tab_id: tab.id },
  }));
  const { click, selected, screen } = await list({ nodes });
  click("b", { ctrlKey: true });
  expect(selected()).toEqual(["a", "b"]);
  await screen.getByRole("button", { name: "Close selected tabs" }).click();
  await expect.poll(() => native.close.mock.calls).toEqual([["b"]]);
});

test("Close is disabled when every selected row is pinned", async () => {
  const { click, screen } = await list({ section: "pinned" });
  click("b", { ctrlKey: true });
  await expect.element(screen.getByRole("button", { name: "Close selected tabs" })).toBeDisabled();
  expect(native.close).not.toHaveBeenCalled();
});

test("Essentials and Mute use only eligible targets and Unmute follows the projection", async () => {
  const { click, screen, publish, snapshot } = await list();
  click("c", { shiftKey: true });
  await screen.getByRole("button", { name: "Add to Essentials" }).click();
  await expect
    .poll(() => native.essential.mock.calls)
    .toEqual([
      ["a", true, null],
      ["b", true, null],
      ["c", true, null],
    ]);
  await screen.getByRole("button", { name: "Mute selected tabs" }).click();
  await expect
    .poll(() => native.mute.mock.calls)
    .toEqual([
      ["a", true],
      ["b", true],
    ]);
  publish({
    tabs: snapshot.tabs.map((tab) =>
      tab.audio ? { ...tab, audio: { ...tab.audio, muted: true } } : tab,
    ),
  });
  await screen.getByRole("button", { name: "Unmute selected tabs" }).click();
  await expect
    .poll(() => native.mute.mock.calls.slice(2))
    .toEqual([
      ["a", false],
      ["b", false],
    ]);
});

test("Move to space sends every selected ID to the chosen space", async () => {
  const { click, screen } = await list();
  click("b", { ctrlKey: true });
  const move = screen.getByRole("combobox", { name: "Move to Space" });
  await expect.element(move).toBeInTheDocument();
  const picker = move.element() as HTMLSelectElement;
  expect([...picker.options].map((option) => option.value)).toEqual(["", "work"]);
  picker.value = "work";
  picker.dispatchEvent(new Event("change", { bubbles: true }));
  await expect
    .poll(() => native.move.mock.calls)
    .toEqual([
      ["a", "work"],
      ["b", "work"],
    ]);
});

test.each([true, false])(
  "bulk mute keeps muted=%s through synchronous projections",
  async (muted) => {
    const { click, screen, publish, snapshot } = await list();
    click("b", { ctrlKey: true });
    const all = snapshot.tabs.map((tab) =>
      tab.audio ? { ...tab, audio: { ...tab.audio, muted: tab.id === "a" ? !muted : true } } : tab,
    );
    publish({ tabs: all });
    native.mute.mockImplementationOnce(async (id, value) => {
      publish({
        tabs: all.map((tab) =>
          tab.id === id && tab.audio ? { ...tab, audio: { ...tab.audio, muted: value } } : tab,
        ),
      });
      return { accepted: true, operation_id: null };
    });
    await screen
      .getByRole("button", { name: muted ? "Mute selected tabs" : "Unmute selected tabs" })
      .click();
    expect(native.mute.mock.calls).toEqual([
      ["a", muted],
      ["b", muted],
    ]);
  },
);

test.each([true, false])(
  "bulk Essentials keeps essential=%s through synchronous projections",
  async (essential) => {
    const { click, screen, publish, snapshot } = await list();
    click("b", { ctrlKey: true });
    const nodes = snapshot.nodes.map((node) => ({
      ...node,
      section: node.id === "a" && essential ? ("today" as const) : ("favorites" as const),
    }));
    publish({ nodes });
    native.essential.mockImplementationOnce(async (id, value) => {
      publish({
        nodes: nodes.map((node) =>
          node.kind.type === "tab" && node.kind.tab_id === id
            ? { ...node, section: value ? "favorites" : "today" }
            : node,
        ),
      });
      return { accepted: true, operation_id: null };
    });
    await screen
      .getByRole("button", { name: essential ? "Add to Essentials" : "Remove from Essentials" })
      .click();
    expect(native.essential.mock.calls).toEqual([
      ["a", essential, null],
      ["b", essential, null],
    ]);
  },
);

test("projection removal prunes selection, and switching space clears it even with shared IDs", async () => {
  const { click, selected, screen, publish, snapshot } = await list();
  click("c", { shiftKey: true });
  publish({ tabs: snapshot.tabs.filter((tab) => tab.id !== "b") });
  expect(screen.container.textContent).toContain("2 tabs selected");
  publish({ tabs: snapshot.tabs.filter((tab) => tab.id === "a") });
  expect(screen.container.querySelector(".selection-bar")).toBeNull();
  publish({ active_space_id: "work" });
  expect(selected()).toEqual([]);
});

test("pinned rows and split members support selection in displayed order", async () => {
  const { click, selected, button } = await list({ section: "pinned", split: ["c", "a"] });
  expect(button("c").hasAttribute("aria-pressed")).toBe(false);
  click("c", { shiftKey: true });
  expect(selected()).toEqual(["c", "a"]);
  expect(button("c").getAttribute("aria-pressed")).toBe("true");
  expect(button("a").getAttribute("aria-pressed")).toBe("true");
  expect(button("b").getAttribute("aria-pressed")).toBe("false");
  expect(native.activate).not.toHaveBeenCalled();
});

test("collapsing a folder prunes its children from selection and bulk actions", async () => {
  const nodes: SidebarNodeView[] = [
    { id: "a", parent_id: null, section: "today", kind: { type: "tab", tab_id: "a" } },
    { id: "folder", parent_id: null, section: "today", kind: { type: "folder", name: "Folder" } },
    { id: "b", parent_id: "folder", section: "today", kind: { type: "tab", tab_id: "b" } },
    { id: "c", parent_id: null, section: "today", kind: { type: "tab", tab_id: "c" } },
  ];
  const { click, selected, screen } = await list({ nodes, all: open.slice(0, 3) });
  click("c", { shiftKey: true });
  expect(selected()).toEqual(["a", "b", "c"]);
  await screen.getByRole("button", { name: "Folder" }).click();
  expect(selected()).toEqual(["a", "c"]);
  expect(screen.container.textContent).toContain("2 tabs selected");
  await screen.getByRole("button", { name: "Close selected tabs" }).click();
  await expect.poll(() => native.close.mock.calls).toEqual([["a"], ["c"]]);
  click("c", { shiftKey: true });
  expect(selected()).toEqual(["a", "c"]);
  await screen.getByRole("button", { name: "Folder" }).click();
  expect(selected()).toEqual(["a", "c"]);
});

test("a modified pointer gesture cannot start a reorder or swallow selection", async () => {
  const { click, button, selected, screen } = await list();
  const handle = button("b");
  const init = { bubbles: true, pointerId: 1, button: 0, isPrimary: true, ctrlKey: true };
  handle.dispatchEvent(new PointerEvent("pointerdown", { ...init, clientX: 20, clientY: 20 }));
  handle.dispatchEvent(new PointerEvent("pointermove", { ...init, clientX: 20, clientY: 80 }));
  handle.dispatchEvent(new PointerEvent("pointerup", { ...init, clientX: 20, clientY: 80 }));
  click("b", { ctrlKey: true });
  expect(selected()).toEqual(["a", "b"]);
  expect(screen.container.querySelector("[data-lifted]")).toBeNull();
  expect(native.essential).not.toHaveBeenCalled();
});

test("split candidate mode retains activation instead of selecting", async () => {
  const { click, selected } = await list({ splitting: true });
  click("b", { ctrlKey: true });
  expect(selected()).toEqual([]);
  expect(native.activate).toHaveBeenCalledExactlyOnceWith("b");
});

test("Remove from Essentials follows the authoritative section for every selected tab", async () => {
  const { click, screen, publish, snapshot } = await list();
  click("b", { ctrlKey: true });
  publish({ nodes: snapshot.nodes.map((node) => ({ ...node, section: "favorites" })) });
  await screen.getByRole("button", { name: "Remove from Essentials" }).click();
  await expect
    .poll(() => native.essential.mock.calls)
    .toEqual([
      ["a", false, null],
      ["b", false, null],
    ]);
});

test("bulk actions wait for two rows and drop a load from the previous space", async () => {
  let finish!: () => void;
  const loading = new Promise<void>((resolve) => (finish = resolve)).then(
    () => import("../components/TabSelectionBar.svelte"),
  );
  vi.mocked(loadSelectionBar).mockReturnValueOnce(loading);
  const { click, screen, publish } = await list();
  click("b");
  expect(loadSelectionBar).not.toHaveBeenCalled();
  click("c", { shiftKey: true });
  await expect.element(screen.getByRole("status")).toHaveTextContent("2 tabs selected");
  expect(loadSelectionBar).toHaveBeenCalledOnce();
  publish({ active_space_id: "work" });
  finish();
  await loading;
  flushSync();
  expect(screen.container.querySelector(".selection-bar")).toBeNull();
  expect(native.close).not.toHaveBeenCalled();

  click("d", { ctrlKey: true });
  await screen.getByRole("button", { name: "Close selected tabs" }).click();
  expect(native.close.mock.calls).toEqual([["a"], ["d"]]);
});

test("bulk actions can retry a failed load without repeating the selection", async () => {
  vi.mocked(loadSelectionBar).mockRejectedValueOnce(new Error("load failed"));
  const { click, screen, selected } = await list();
  click("b", { ctrlKey: true });
  await expect.element(screen.getByRole("alert")).toBeVisible();
  expect(selected()).toEqual(["a", "b"]);
  await screen.getByRole("button", { name: "Try again" }).click();
  await expect.element(screen.getByRole("button", { name: "Close selected tabs" })).toBeVisible();
  expect(native.close).not.toHaveBeenCalled();
  expect(loadSelectionBar).toHaveBeenCalledTimes(2);
});

test("bulk actions stay busy after clearing and reselecting rows in the same space", async () => {
  const { click, screen } = await list();
  const close = screen.getByRole("button", { name: "Close selected tabs" });
  const finish = holdNextClose();
  click("b", { ctrlKey: true });
  await close.click();
  await screen.getByRole("button", { name: "Clear tab selection" }).click();
  click("c", { ctrlKey: true });
  await expect.element(close).toBeDisabled();
  finish(true);
  await expect.element(close).toBeEnabled();
  expect(native.close.mock.calls).toEqual([["a"], ["b"]]);
});

function holdNextClose() {
  let finish!: (accepted: boolean) => void;
  native.close.mockReturnValueOnce(
    new Promise((resolve) => {
      finish = (accepted) => resolve({ accepted, operation_id: null });
    }),
  );
  return finish;
}

test("returning to a space starts a new batch even if the old one is still waiting", async () => {
  const { click, screen, publish } = await list();
  const close = screen.getByRole("button", { name: "Close selected tabs" });
  const first = holdNextClose();
  click("b", { ctrlKey: true });
  await close.click();
  await expect.element(close).toBeDisabled();

  publish({ active_space_id: "work" });
  publish({ active_space_id: "home" });
  click("b", { ctrlKey: true });
  await expect.element(close).toBeVisible();
  expect(close.element().matches(":disabled")).toBe(false);
  const second = holdNextClose();
  await close.click();
  await expect.element(close).toBeDisabled();

  first(false);
  await new Promise((resolve) => setTimeout(resolve, 0));
  expect(notice()).toBeNull();
  await expect.element(close).toBeDisabled();
  second(true);
  await expect.element(close).toBeEnabled();
  expect(native.close.mock.calls).toEqual([["a"], ["b"], ["a"], ["b"]]);
});

test("a profile switch during dispatch stops the remaining closes, even with shared IDs", async () => {
  const { click, screen, publish } = await list();
  native.close.mockImplementationOnce(async () => {
    publish({ profile: { id: "p2", name: "Work", kind: "default" } });
    return { accepted: true, operation_id: null };
  });
  click("c", { shiftKey: true });
  await screen.getByRole("button", { name: "Close selected tabs" }).click();
  expect(native.close.mock.calls).toEqual([["a"]]);
  expect(notice()).toBeNull();
});

test.each(["profile", "unmount"])(
  "a late close after %s leaves the current notice alone",
  async (change) => {
    const { click, screen, publish } = await list();
    const finish = holdNextClose();
    click("b", { ctrlKey: true });
    await screen.getByRole("button", { name: "Close selected tabs" }).click();
    if (change === "profile") publish({ profile: { id: "p2", name: "Work", kind: "default" } });
    else await screen.unmount();
    show("Link copied");
    finish(false);
    await new Promise((resolve) => setTimeout(resolve, 0));
    expect(notice()?.text).toBe("Link copied");
  },
);

test("a failed batch in the same space is still reported after the rows disappear", async () => {
  const { click, screen, publish } = await list();
  const finish = holdNextClose();
  click("b", { ctrlKey: true });
  await screen.getByRole("button", { name: "Close selected tabs" }).click();
  publish({ tabs: [] });
  finish(false);
  await expect.poll(() => notice()?.text).toContain("Could not apply an action");
});

test("a rejected close does not prevent closing the other selected tabs", async () => {
  const { click, screen } = await list();
  native.close.mockRejectedValueOnce(new Error("transport"));
  click("b", { ctrlKey: true });
  await screen.getByRole("button", { name: "Close selected tabs" }).click();
  await expect.poll(() => native.close.mock.calls).toEqual([["a"], ["b"]]);
  await expect.poll(() => notice()?.text).toContain("Could not apply an action");
});
