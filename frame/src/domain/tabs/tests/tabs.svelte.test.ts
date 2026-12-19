import { beforeEach, describe, expect, it, vi } from "vitest";
import type { ItemsState, TabView } from "$shared/ipc/bindings";
import { spaceFixture } from "$shared/testing/fixtures";

const harness = vi.hoisted(() => {
  const order: string[] = [];
  const listeners: {
    restore?: (event: { payload: ItemsState }) => void;
    items?: (event: { payload: ItemsState }) => void;
    tab?: (event: { payload: TabView }) => void;
    presentation?: (event: { payload: { tab: TabView; active: string | null } }) => void;
  } = {};
  const stops = [vi.fn(), vi.fn(), vi.fn(), vi.fn()];

  return {
    order,
    listeners,
    stops,
    flushSync: vi.fn((callback: () => void) => callback()),
    tabsBootstrap: vi.fn(async () => {
      order.push("bootstrap");
    }),
  };
});

vi.mock("svelte", () => ({ flushSync: harness.flushSync }));
vi.mock("$shared/ipc/bindings", async () => {
  const { mockBindings } = await import("$shared/testing/bindings");
  return mockBindings({
    tabsBootstrap: harness.tabsBootstrap,
    tabsOpen: vi.fn(),
    tabsActivate: vi.fn(),
    tabsClose: vi.fn(),
    tabsNavigate: vi.fn(),
    tabsReload: vi.fn(),
    tabsBack: vi.fn(),
    tabsForward: vi.fn(),
    tabsSplit: vi.fn(),
    tabsUnsplit: vi.fn(),
    sidebarSetHidden: async () => {},
    sidebarPeek: async () => {},
    sidebarSetWidth: vi.fn(),
    tabDragOver: vi.fn(),
    tabDrop: vi.fn(),
    tabMenuPopup: vi.fn(),
  });
});
vi.mock("$shared/ipc/native-events", () => ({
  events: {
    itemsChanged: {
      listen: vi.fn((listener: (event: { payload: ItemsState }) => void) => {
        harness.order.push("items");
        harness.listeners.items = listener;
        return Promise.resolve(harness.stops[0]);
      }),
    },
    tabChanged: {
      listen: vi.fn((listener: (event: { payload: TabView }) => void) => {
        harness.order.push("tab");
        harness.listeners.tab = listener;
        return Promise.resolve(harness.stops[1]);
      }),
    },
    browserReturn: {
      listen: vi.fn((listener: (event: { payload: ItemsState }) => void) => {
        harness.order.push("restore");
        harness.listeners.restore = listener;
        return Promise.resolve(harness.stops[3]);
      }),
    },
    presentationTab: {
      listen: vi.fn(
        (listener: (event: { payload: { tab: TabView; active: string | null } }) => void) => {
          harness.order.push("presentation");
          harness.listeners.presentation = listener;
          return Promise.resolve(harness.stops[2]);
        },
      ),
    },
  },
}));

function revision(value: number): string {
  return value.toString(16).padStart(32, "0");
}

function tab(id: string, value: number, title = `Tab ${id}`): TabView {
  return {
    id,
    projection_revision: revision(value),
    title,
    url: `https://${id}.example/`,
    loading: false,
    can_go_back: false,
    can_go_forward: false,
    icon: null,
  };
}

describe("Svelte tab state lifecycle", () => {
  beforeEach(() => {
    vi.resetModules();
    harness.order.length = 0;
    delete harness.listeners.items;
    delete harness.listeners.tab;
    delete harness.listeners.presentation;
    harness.flushSync.mockClear();
    harness.tabsBootstrap.mockClear();
    for (const stop of harness.stops) stop.mockClear();
  });

  it("installs every scoped projection listener before bootstrap and only once", async () => {
    const state = await import("../tabs.svelte");
    const first = state.init();
    const second = state.init();

    expect(first).toBe(second);
    expect(harness.order).toEqual(["items", "tab", "restore", "presentation"]);

    await first;
    expect(harness.order).toEqual(["items", "tab", "restore", "presentation", "bootstrap"]);

    state.dispose();
    state.dispose();
    expect(harness.stops.map((stop) => stop.mock.calls.length)).toEqual([1, 1, 1, 1]);
  });

  it("offers no close on the window's one empty new tab", async () => {
    const state = await import("../tabs.svelte");
    await state.init();
    const snapshot = (value: number, tabs: TabView[]): ItemsState => ({
      projection_revision: revision(value),
      profile: { id: "profile-a", name: "Personal", kind: "default" },
      spaces: [spaceFixture("space-a", "Main")],
      active_space_id: "space-a",
      nodes: [],
      tabs,
      active: tabs[0]?.id ?? null,
      split_group: null,
    });
    const empty = { ...tab("fresh", 1), url: null };
    harness.listeners.items?.({ payload: snapshot(2, [empty]) });
    expect(state.loneNewTab("fresh")).toBe(true);
    harness.listeners.items?.({ payload: snapshot(3, [tab("fresh", 3)]) });
    expect(state.loneNewTab("fresh")).toBe(false);
    harness.listeners.items?.({ payload: snapshot(4, [empty, tab("page", 4)]) });
    expect(state.loneNewTab("fresh")).toBe(false);
    state.dispose();
  });

  it("hands the address of the tab a menu was opened on to its command once", async () => {
    const state = await import("../tabs.svelte");
    await state.init();
    expect(state.takeMenuTargetUrl()).toBeNull();

    harness.listeners.items?.({
      payload: {
        projection_revision: revision(2),
        profile: { id: "profile-a", name: "Personal", kind: "default" },
        spaces: [spaceFixture("space-a", "Main")],
        active_space_id: "space-a",
        nodes: [],
        tabs: [tab("a", 2), tab("b", 2)],
        active: "a",
        split_group: null,
      },
    });
    state.openTabMenu("b", 10, 20);

    expect(state.takeMenuTargetUrl()).toBe("https://b.example/");
    expect(state.takeMenuTargetUrl()).toBeNull();
    state.dispose();
  });

  it("publishes presentation state inside the synchronous Svelte flush", async () => {
    const state = await import("../tabs.svelte");
    await state.init();

    const first = tab("a", 1);
    harness.listeners.items?.({
      payload: {
        projection_revision: revision(2),
        profile: {
          id: "profile-a",
          name: "Personal",
          kind: "default",
        },
        spaces: [spaceFixture("space-a", "Main")],
        active_space_id: "space-a",
        nodes: [
          {
            id: "a",
            parent_id: null,
            section: "today",
            kind: { type: "tab", tab_id: "a" },
          },
        ],
        tabs: [first],
        active: "a",
        split_group: null,
      },
    });

    const presented = tab("a", 3, "Committed");
    harness.listeners.presentation?.({ payload: { tab: presented, active: null } });

    expect(harness.flushSync).toHaveBeenCalledOnce();
    expect(state.tabs()[0]).toBe(presented);
    expect(state.activeId()).toBeNull();

    state.dispose();
  });

  it("offers a split only where native would take one", async () => {
    const state = await import("../tabs.svelte");
    await state.init();
    const internal = (id: string, value: number) => ({
      ...tab(id, value),
      url: null,
      content: "settings" as const,
    });
    const snapshot = (
      value: number,
      tabs: TabView[],
      active: string | null,
      split: ItemsState["split_group"] = null,
    ): ItemsState => ({
      projection_revision: revision(value),
      profile: { id: "profile-a", name: "Personal", kind: "default" },
      spaces: [spaceFixture("space-a", "Main")],
      active_space_id: "space-a",
      nodes: [],
      tabs,
      active,
      split_group: split,
    });

    harness.listeners.items?.({ payload: snapshot(2, [tab("a", 2), tab("b", 2)], "a") });
    expect(state.canSplitWith("b")).toBe(true);
    expect(state.canSplitActive()).toBe(true);

    // An internal page is not a browser pane, whichever side it is on.
    harness.listeners.items?.({ payload: snapshot(3, [internal("s", 3), tab("a", 3)], "s") });
    expect(state.canSplitWith("a")).toBe(false);
    expect(state.canSplitActive()).toBe(false);
    harness.listeners.items?.({ payload: snapshot(4, [tab("a", 4), internal("s", 4)], "a") });
    expect(state.canSplitWith("s")).toBe(false);

    // A tab already in the split is not a second pane, and a full split has no room.
    harness.listeners.items?.({
      payload: snapshot(5, [tab("a", 5), tab("b", 5), tab("c", 5)], "a", { members: ["a", "b"] }),
    });
    expect(state.canSplitWith("b")).toBe(false);
    expect(state.canSplitWith("c")).toBe(true);

    const panes = Array.from({ length: 8 }, (_, index) => tab(`t${index}`, 6));
    harness.listeners.items?.({
      payload: snapshot(6, [...panes, tab("x", 6)], "t0", {
        members: panes.map((pane) => pane.id),
      }),
    });
    expect(state.canSplitWith("x")).toBe(false);
    expect(state.canSplitActive()).toBe(false);
    state.dispose();
  });

  it("echoes a chosen tab until native confirms it and drops the echo otherwise", async () => {
    vi.useFakeTimers();
    try {
      const state = await import("../tabs.svelte");
      await state.init();
      const snapshot = (value: number, active: string | null): ItemsState => ({
        projection_revision: revision(value),
        profile: { id: "profile-a", name: "Personal", kind: "default" },
        spaces: [spaceFixture("space-a", "Main")],
        active_space_id: "space-a",
        nodes: [],
        tabs: [tab("a", 2), tab("b", 2)],
        active,
        split_group: null,
      });
      harness.listeners.items?.({ payload: snapshot(2, "a") });
      expect(state.shownActiveId()).toBe("a");

      // The click shows at once, while the confirmed projection stays put.
      state.activate("b");
      expect(state.activeId()).toBe("a");
      expect(state.pendingActiveId()).toBe("b");
      expect(state.shownActiveId()).toBe("b");

      // Native confirms: the echo leaves without a second visual change.
      harness.listeners.items?.({ payload: snapshot(3, "b") });
      expect(state.activeId()).toBe("b");
      expect(state.pendingActiveId()).toBeNull();
      expect(state.shownActiveId()).toBe("b");

      // A choice native never confirms falls back to the confirmed tab.
      state.activate("a");
      expect(state.shownActiveId()).toBe("a");
      vi.advanceTimersByTime(1500);
      expect(state.pendingActiveId()).toBeNull();
      expect(state.shownActiveId()).toBe("b");
      state.dispose();
    } finally {
      vi.useRealTimers();
    }
  });

  it("caps split groups at three panes and exposes typed split membership", async () => {
    const state = await import("../tabs.svelte");
    await state.init();
    const pane = (id: string, index: number, focused: boolean): TabView => ({
      ...tab(id, 7),
      split_group_id: "split:a:b:c",
      split_index: index,
      split_count: 3,
      is_split_focused: focused,
    });
    const three = [pane("a", 0, false), pane("b", 1, true), pane("c", 2, false)];
    harness.listeners.items?.({
      payload: {
        projection_revision: revision(7),
        profile: { id: "profile-a", name: "Personal", kind: "default" },
        spaces: [spaceFixture("space-a", "Main")],
        active_space_id: "space-a",
        nodes: [],
        tabs: [...three, tab("x", 7)],
        active: "b",
        split_group: { members: ["a", "b", "c"] },
      },
    });
    expect(state.MAX_SPLIT_PANES).toBe(3);
    expect(state.splitMembership(three[1])).toEqual({
      groupId: "split:a:b:c",
      index: 1,
      count: 3,
      focused: true,
    });
    expect(state.splitMembership(three[0])?.focused).toBe(false);
    expect(state.splitMembership(tab("x", 7))).toBeNull();
    // A full three-pane group admits no fourth tab.
    expect(state.canSplitWith("x")).toBe(false);
    expect(state.canSplitActive()).toBe(false);

    harness.listeners.items?.({
      payload: {
        projection_revision: revision(8),
        profile: { id: "profile-a", name: "Personal", kind: "default" },
        spaces: [spaceFixture("space-a", "Main")],
        active_space_id: "space-a",
        nodes: [],
        tabs: [tab("a", 8), tab("b", 8), tab("c", 8)],
        active: "a",
        split_group: { members: ["a", "b"] },
      },
    });
    // With room for one more pane the third tab is admitted.
    expect(state.canSplitWith("c")).toBe(true);
    state.dispose();
  });
});
