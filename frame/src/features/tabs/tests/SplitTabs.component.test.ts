import { afterEach, expect, test, vi } from "vitest";
import { page } from "vitest/browser";
import { render } from "vitest-browser-svelte";
import { flushSync } from "svelte";
import "$styles/global.css";
import type { ItemsState, SidebarNodeView } from "$shared/ipc/bindings";
import { emitNativeEvent } from "$shared/testing/native-events";
import { revision, spaceFixture, tabFixture } from "$shared/testing/fixtures";
import { tabs } from "$domain/tabs";
import TabList from "../components/TabList.svelte";
import { sidebarTree } from "../lib/sidebar-model";

vi.mock("$shared/platform", () => ({ IS_MAC: false, IS_WINDOWS: true }));
vi.mock("$shared/ipc/bindings", async () => {
  const { mockBindings } = await import("$shared/testing/bindings");
  const ok = async () => ({ accepted: true, operation_id: null });
  return mockBindings({
    tabsBootstrap: async () => {},
    tabsActivate: ok,
    tabsClose: ok,
    tabsSetEssential: ok,
    tabSetMuted: ok,
    spacesMoveTab: ok,
    tabDragOver: async () => {},
    swipeRegion: async () => false,
  });
});

afterEach(() => {
  tabs.dispose();
  vi.clearAllMocks();
});

let sequence = 2000;

async function horizontalSplit(count: 2 | 3) {
  await page.viewport(900, 120);
  await tabs.init();
  const ids = ["a", "b", "c"].slice(0, count);
  const group = `split:${ids.join(":")}`;
  const all = ids.map((id, index) =>
    tabFixture({
      id,
      title: `Tab ${id}`,
      split_group_id: group,
      split_index: index,
      split_count: count,
      is_split_focused: index === 0,
    }),
  );
  const nodes: SidebarNodeView[] = all.map((tab) => ({
    id: tab.id,
    parent_id: null,
    section: "today",
    kind: { type: "tab", tab_id: tab.id },
  }));
  const snapshot: ItemsState = {
    projection_revision: revision(++sequence),
    profile: null,
    spaces: [spaceFixture("home", "Home")],
    active_space_id: "home",
    nodes,
    tabs: all,
    active: "a",
    split_group: { members: ids },
  };
  flushSync(() => emitNativeEvent("itemsChanged", snapshot));
  const tree = sidebarTree(nodes, all);
  const screen = await render(TabList, {
    entries: tree.today,
    section: "today",
    label: "Open tabs",
    splitting: false,
    axis: "x",
    onSelect: vi.fn(),
  });
  const groupEl = screen.container.querySelector<HTMLElement>("li.split-group")!;
  return { screen, groupEl };
}

test("a two-pane split group in the top bar is one compact 112px object", async () => {
  const { screen, groupEl } = await horizontalSplit(2);
  expect(groupEl.dataset.splitCount).toBe("2");
  expect(groupEl.getBoundingClientRect().width).toBe(112);
  expect(getComputedStyle(groupEl).borderTopWidth).toBe("1px");
  expect(getComputedStyle(groupEl).overflow).toBe("hidden");
  const cells = [...groupEl.querySelectorAll<HTMLElement>(".browse-tab")];
  expect(cells).toHaveLength(2);
  expect(cells[0]!.dataset.split).toBe("2");
  expect(cells[1]!.dataset.split).toBe("2");
  expect(getComputedStyle(cells[0]!).borderInlineStartWidth).toBe("0px");
  expect(getComputedStyle(cells[1]!).borderInlineStartWidth).toBe("1px");
  for (const cell of cells) {
    const cellRect = cell.getBoundingClientRect();
    expect(cellRect.width).toBeCloseTo(55, 1);
    const glyph = cell.querySelector<HTMLElement>(".tab-split")!;
    const close = cell.querySelector<HTMLElement>(".tab-close")!;
    const favicon = cell.querySelector<HTMLElement>(".favicon")!;
    const glyphRect = glyph.getBoundingClientRect();
    const closeRect = close.getBoundingClientRect();
    expect(glyphRect.left).toBeGreaterThanOrEqual(cellRect.left);
    expect(glyphRect.right).toBeLessThanOrEqual(cellRect.right);
    expect(Math.abs(glyphRect.left - closeRect.left)).toBeLessThanOrEqual(0.5);
    expect(favicon.getBoundingClientRect().right).toBeLessThanOrEqual(glyphRect.left);
    expect(getComputedStyle(cell.querySelector(".tab-label")!).display).toBe("none");
  }
  screen.unmount();
});

test("a three-pane split group stays compact at 168px with three equal cells", async () => {
  const { screen, groupEl } = await horizontalSplit(3);
  expect(groupEl.dataset.splitCount).toBe("3");
  expect(groupEl.getBoundingClientRect().width).toBe(168);
  const cells = [...groupEl.querySelectorAll<HTMLElement>(".browse-tab")];
  expect(cells).toHaveLength(3);
  for (const cell of cells) {
    expect(cell.dataset.split).toBe("3");
    expect(cell.getBoundingClientRect().width).toBeCloseTo(166 / 3, 1);
    expect(cell.querySelectorAll(".tab-split-cell")).toHaveLength(3);
  }
  expect(getComputedStyle(cells[1]!).borderInlineStartWidth).toBe("1px");
  expect(getComputedStyle(cells[2]!).borderInlineStartWidth).toBe("1px");
  screen.unmount();
});
