import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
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

  describe("the first session", () => {
    function session(value: number): ItemsState {
      return {
        projection_revision: revision(value),
        profile: { id: "p", name: "Personal", kind: "default" },
        spaces: [spaceFixture("home", "Home")],
        active_space_id: "home",
        nodes: [],
        tabs: [],
        active: null,
        split_group: null,
      };
    }

    let state: typeof import("../tabs.svelte");

    beforeEach(async () => {
      state = await import("../tabs.svelte");
      vi.useFakeTimers();
    });

    afterEach(() => {
      state.dispose();
      harness.tabsBootstrap.mockReset();
      vi.useRealTimers();
    });

    it("never reports readiness after every bootstrap invocation failed", async () => {
      harness.tabsBootstrap.mockRejectedValue(new Error("not attached"));
      const failed = expect(state.init()).rejects.toThrow("tab bootstrap failed");
      await vi.advanceTimersByTimeAsync(5000);
      expect(harness.tabsBootstrap).toHaveBeenCalledTimes(20);
      await failed;
      expect(harness.stops.map((stop) => stop.mock.calls.length)).toEqual([1, 1, 1, 1]);

      harness.tabsBootstrap.mockReset();
      await state.init();
      expect(harness.tabsBootstrap).toHaveBeenCalledOnce();
    });

    it("keeps the original listener set when the last retry succeeds", async () => {
      for (let i = 0; i < 19; i++)
        harness.tabsBootstrap.mockRejectedValueOnce(new Error("not attached"));
      const ready = state.init();
      await vi.advanceTimersByTimeAsync(4750);
      await ready;
      expect(harness.tabsBootstrap).toHaveBeenCalledTimes(20);
      expect(harness.order.filter((entry) => entry === "items")).toHaveLength(1);
      expect(harness.stops.some((stop) => stop.mock.calls.length)).toBe(false);
    });

    it("cannot retry into the next document after disposal", async () => {
      harness.tabsBootstrap.mockRejectedValueOnce(new Error("not attached"));
      const first = state.init();
      await vi.advanceTimersByTimeAsync(1);
      state.dispose();
      await vi.advanceTimersByTimeAsync(0);
      expect(vi.getTimerCount()).toBe(0);
      const next = state.init();
      await vi.advanceTimersByTimeAsync(5000);
      await Promise.all([first, next]);
      expect(harness.tabsBootstrap).toHaveBeenCalledTimes(2);
      expect(harness.stops.map((stop) => stop.mock.calls.length)).toEqual([1, 1, 1, 1]);
    });

    it("waits for a fresh session even if bootstrap returned or a tab arrived first", async () => {
      await state.init();
      const shown = vi.fn();
      const pending = state.waitForSession();
      expect(state.waitForSession()).toBe(pending);
      const ready = pending.then(shown);
      harness.listeners.tab?.({ payload: tab("a", 3) });
      harness.listeners.items?.({ payload: session(2) });
      harness.listeners.items?.({ payload: { ...session(4), profile: null } });
      harness.listeners.items?.({ payload: { ...session(5), active_space_id: "missing" } });
      harness.listeners.items?.({ payload: { ...session(6), active: "missing" } });
      await vi.advanceTimersByTimeAsync(1999);
      expect(shown).not.toHaveBeenCalled();
      expect(harness.tabsBootstrap).toHaveBeenCalledOnce();
      await vi.advanceTimersByTimeAsync(1);
      expect(harness.tabsBootstrap).toHaveBeenCalledTimes(2);
      harness.listeners.items?.({ payload: session(7) });
      await ready;
      expect(shown).toHaveBeenCalledOnce();
      expect(state.activeSpaceId()).toBe("home");
      expect(vi.getTimerCount()).toBe(0);
    });

    it("accepts a session delivered before a lost command reply", async () => {
      harness.tabsBootstrap.mockImplementationOnce(() => {
        harness.listeners.items?.({ payload: session(1) });
        return new Promise<void>(() => {});
      });
      await state.init().then(state.waitForSession);
      expect(state.profile()?.id).toBe("p");
      expect(harness.tabsBootstrap).toHaveBeenCalledOnce();
    });

    it("keeps a snapshot delivered during the last failed attempt", async () => {
      for (let i = 0; i < 19; i++)
        harness.tabsBootstrap.mockRejectedValueOnce(new Error("not attached"));
      harness.tabsBootstrap.mockImplementationOnce(() => {
        harness.listeners.items?.({ payload: session(1) });
        throw new Error("reply lost");
      });
      const ready = state
        .init()
        .then(state.waitForSession)
        .then(
          () => true,
          () => false,
        );
      await vi.advanceTimersByTimeAsync(5000);
      expect(await ready).toBe(true);
      expect(state.profile()?.id).toBe("p");
      expect(harness.tabsBootstrap).toHaveBeenCalledTimes(20);
    });

    it("bounds snapshot requests and accepts a late empty space", async () => {
      await state.init();
      harness.tabsBootstrap.mockRejectedValueOnce(new Error("not attached"));
      const shown = vi.fn();
      const ready = state.waitForSession().then(shown);
      await vi.advanceTimersByTimeAsync(12000);
      expect(harness.tabsBootstrap).toHaveBeenCalledTimes(3);
      expect(shown).not.toHaveBeenCalled();
      harness.listeners.items?.({ payload: session(2) });
      await ready;
      expect(shown).toHaveBeenCalledOnce();
    });

    it("does not reuse a session or listeners across a remount", async () => {
      await state.init();
      const old = harness.listeners.items!;
      old({ payload: session(1) });
      await state.waitForSession();
      state.dispose();
      await state.init();
      const ready = state.waitForSession();
      old({ payload: session(8) });
      await vi.advanceTimersByTimeAsync(2000);
      expect(harness.tabsBootstrap).toHaveBeenCalledTimes(3);
      state.dispose();
      await ready;
      await vi.advanceTimersByTimeAsync(10000);
      expect(harness.tabsBootstrap).toHaveBeenCalledTimes(3);
      expect(vi.getTimerCount()).toBe(0);
    });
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
});
