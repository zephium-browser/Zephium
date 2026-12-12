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

function items(value: number, tabs: TabView[], overrides: Partial<ItemsState> = {}): ItemsState {
  return {
    projection_revision: revision(value),
    profile: { id: "profile-a", name: "Personal", kind: "default" },
    spaces: [spaceFixture("space-a", "Main")],
    active_space_id: "space-a",
    nodes: tabs.map((candidate) => ({
      id: candidate.id,
      parent_id: null,
      section: "today" as const,
      kind: { type: "tab" as const, tab_id: candidate.id },
    })),
    tabs,
    active: tabs[0]?.id ?? null,
    split_group: null,
    ...overrides,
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
    const empty = (value: number) => ({ ...tab("fresh", value), url: null });
    harness.listeners.items?.({ payload: items(2, [empty(2)]) });
    expect(state.loneNewTab("fresh")).toBe(true);
    harness.listeners.items?.({ payload: items(3, [tab("fresh", 3)]) });
    expect(state.loneNewTab("fresh")).toBe(false);
    harness.listeners.items?.({ payload: items(4, [empty(4), tab("page", 4)]) });
    expect(state.loneNewTab("fresh")).toBe(false);
    state.dispose();
  });

  it("offers the lone new tab's close wherever native would close it", async () => {
    const state = await import("../tabs.svelte");
    await state.init();
    const empty = (value: number) => ({ ...tab("fresh", value), url: null });

    // A page on its way in is no longer untouched.
    harness.listeners.items?.({ payload: items(2, [{ ...empty(2), loading: true }]) });
    expect(state.loneNewTab("fresh")).toBe(false);

    // A private window closes with its last tab instead of keeping one.
    harness.listeners.items?.({
      payload: items(3, [empty(3)], {
        profile: { id: "profile-p", name: "Private", kind: "incognito" },
      }),
    });
    expect(state.loneNewTab("fresh")).toBe(false);

    // Only Today tabs stand in for the window; a kept site does not.
    harness.listeners.items?.({
      payload: items(4, [empty(4), tab("kept", 4)], {
        nodes: [
          {
            id: "kept",
            parent_id: null,
            section: "favorites",
            kind: { type: "tab", tab_id: "kept" },
          },
          {
            id: "fresh",
            parent_id: null,
            section: "today",
            kind: { type: "tab", tab_id: "fresh" },
          },
        ],
      }),
    });
    expect(state.loneNewTab("fresh")).toBe(true);

    // A tab that is not in front is not the window's one tab.
    harness.listeners.items?.({ payload: items(5, [empty(5)], { active: null }) });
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
});
