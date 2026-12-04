import { describe, expect, it, vi } from "vitest";

const native = vi.hoisted(() => ({
  width: vi.fn(async (_width: number | null, _travel: boolean, _revision: number | null) => {}),
  hidden: vi.fn(async (_hidden: boolean) => {}),
}));

vi.mock("$shared/ipc/bindings", async () => {
  const { mockBindings } = await import("$shared/testing/bindings");
  return mockBindings({
    sidebarSetWidth: native.width,
    sidebarSetHidden: native.hidden,
    settingSet: vi.fn(async () => ({ operation_id: null, accepted: true })),
    settingGet: vi.fn(async () => null),
  });
});

const {
  COMPACT_WIDTH,
  MAX_EXPANDED_WIDTH,
  MIN_EXPANDED_WIDTH,
  SNAP_THRESHOLD,
  applyDragWidth,
  adoptResizeWidth,
  beginSidebarResize,
  finishSidebarResize,
  cancelSidebarResize,
  expanded,
  effectiveWidth,
  expandBriefly,
  fullColumnShown,
  isHidden,
  resolveDragWidth,
  adoptMode,
  hasPanel,
  holdShown,
  holdTool,
  setMode,
  sidebarMode,
  toggleMode,
} = await import("../sidebar-mode.svelte");
/** Native lays out the whole left side: the toolbar, then the sidebar beside it. */
const whole = (side: number) => COMPACT_WIDTH + side;

describe("temporary full browser column", () => {
  it("holds a hidden column until every owner releases, without changing the chosen mode", () => {
    setMode("hidden");
    const first = expandBriefly({ fullColumn: true });
    const second = expandBriefly({ fullColumn: true });
    try {
      expect(fullColumnShown()).toBe(true);
      expect(sidebarMode()).toBe("hidden");
      expect(isHidden()).toBe(false);
      expect(effectiveWidth()).toBe(whole(expanded()));
      first();
      first();
      expect(fullColumnShown()).toBe(true);
      expect(effectiveWidth()).toBe(whole(expanded()));
      second();
      expect(fullColumnShown()).toBe(false);
      expect(isHidden()).toBe(true);
      expect(effectiveWidth()).toBe(whole(expanded()));
    } finally {
      first();
      second();
      setMode("default");
    }
  });

  it("keeps a mode deliberately chosen while the column was held", () => {
    setMode("hidden");
    const release = expandBriefly({ fullColumn: true });
    try {
      setMode("default");
      release();
      expect(sidebarMode()).toBe("default");
      expect(isHidden()).toBe(false);
    } finally {
      release();
      setMode("default");
    }
  });
});

describe("resolveDragWidth", () => {
  it("snaps to icons only below the threshold", () => {
    for (const value of [0, 1, COMPACT_WIDTH, whole(SNAP_THRESHOLD - 1)]) {
      expect(resolveDragWidth(value).mode).toBe("compact");
    }
  });

  it("expands at and above the threshold", () => {
    expect(resolveDragWidth(whole(SNAP_THRESHOLD)).mode).toBe("default");
    expect(resolveDragWidth(300).mode).toBe("default");
  });

  it("never settles between the two designed shapes", () => {
    // Anything that resolves to `default` must be a legal expanded width, so a
    // drag can never leave the sidebar at an in-between size.
    for (let value = 0; value <= 600; value += 7) {
      const resolved = resolveDragWidth(value);
      if (resolved.mode === "default") {
        expect(resolved.expanded).toBeGreaterThanOrEqual(MIN_EXPANDED_WIDTH);
        expect(resolved.expanded).toBeLessThanOrEqual(MAX_EXPANDED_WIDTH);
      }
    }
  });

  it("treats a non-finite width as put away rather than propagating it", () => {
    for (const value of [Number.NaN, Number.POSITIVE_INFINITY, Number.NEGATIVE_INFINITY]) {
      expect(resolveDragWidth(value).mode).toBe("hidden");
    }
  });
});

describe("which width changes the page travels with", () => {
  const last = () => native.width.mock.calls.at(-1)?.slice(0, 2) as unknown as [number, boolean];

  const hidden = () => native.hidden.mock.calls.at(-1)?.[0];

  it("slides for a deliberate change of shape and follows a drag directly", () => {
    const width = expanded();
    toggleMode();
    // Hidden, the column keeps its width for when it comes over the page.
    expect(last()).toEqual([whole(width), true]);
    expect(hidden()).toBe(true);
    toggleMode();
    expect(last()[1]).toBe(true);
    expect(hidden()).toBe(false);

    applyDragWidth(300);
    expect(last()).toEqual([300, false]);
    applyDragWidth(310);
    expect(last()).toEqual([310, false]);

    // Crossing the snap point is a change of shape, however it was reached.
    applyDragWidth(whole(SNAP_THRESHOLD - 1));
    expect(last()).toEqual([COMPACT_WIDTH, true]);
    expect(hidden()).toBe(false);
    expect(sidebarMode()).toBe("compact");
    applyDragWidth(whole(SNAP_THRESHOLD + 40));
    expect(last()).toEqual([whole(MIN_EXPANDED_WIDTH), true]);
    expect(sidebarMode()).toBe("default");
    applyDragWidth(310);
  });

  it("brings the column back at the width it was hidden from", () => {
    setMode("compact");
    toggleMode();
    expect(sidebarMode()).toBe("hidden");
    toggleMode();
    expect(sidebarMode()).toBe("compact");
    expect(last()).toEqual([COMPACT_WIDTH, true]);
    setMode("default");
    toggleMode();
    toggleMode();
    expect(sidebarMode()).toBe("default");
  });

  it("keeps a hidden column out while a rail destination holds it", () => {
    toggleMode();
    expect(hidden()).toBe(true);
    holdShown(true);
    expect(hidden()).toBe(false);
    holdShown(false);
    expect(hidden()).toBe(true);
    toggleMode();
  });

  it("keeps icons only as a width a person chose", () => {
    // The store reports the last toggle's save first, as it would.
    adoptMode("default");
    adoptMode("compact");
    expect(sidebarMode()).toBe("compact");
    adoptMode("default");
  });

  it("a tool takes the sidebar's place at its own width, and the page travels both ways", () => {
    setMode("compact");
    expect(effectiveWidth()).toBe(COMPACT_WIDTH);
    expect(hasPanel()).toBe(false);
    holdTool(400);
    expect(effectiveWidth()).toBe(whole(400));
    expect(last()).toEqual([whole(400), true]);
    holdTool(90);
    expect(effectiveWidth()).toBe(whole(MIN_EXPANDED_WIDTH));
    holdTool(null);
    expect(effectiveWidth()).toBe(COMPACT_WIDTH);
    expect(last()).toEqual([COMPACT_WIDTH, true]);
    setMode("default");
  });

  it("keeps the sidebar and layout fixed while a guide moves, then commits once, travelling", () => {
    const originalWidth = expanded();
    const originalMode = sidebarMode();
    const before = native.width.mock.calls.length;
    beginSidebarResize();
    applyDragWidth(315);
    expect(expanded()).toBe(originalWidth);
    expect(sidebarMode()).toBe(originalMode);
    expect(native.width.mock.calls.length).toBe(before);
    finishSidebarResize(315);
    expect(native.width.mock.calls.length).toBe(before + 1);
    expect(last()).toEqual([315, true]);
  });

  it("cancellation leaves the original shape untouched and emits no layout", () => {
    const originalMode = sidebarMode();
    const originalWidth = expanded();
    const before = native.width.mock.calls.length;
    beginSidebarResize();
    applyDragWidth(SNAP_THRESHOLD - 1);
    cancelSidebarResize();
    finishSidebarResize(300);
    expect(sidebarMode()).toBe(originalMode);
    expect(expanded()).toBe(originalWidth);
    expect(native.width.mock.calls.length).toBe(before);
  });

  it("lands an overshooting release on the nearest bound instead of dropping it", () => {
    beginSidebarResize();
    finishSidebarResize(whole(MAX_EXPANDED_WIDTH + 200));
    expect(expanded()).toBe(MAX_EXPANDED_WIDTH);
    expect(last()).toEqual([whole(MAX_EXPANDED_WIDTH), true]);
    beginSidebarResize();
    finishSidebarResize(315);
  });

  it("adopts a native selection without dispatching a second width change", () => {
    const before = native.width.mock.calls.length;
    adoptResizeWidth(whole(320));
    expect(expanded()).toBe(320);
    expect(native.width.mock.calls.length).toBe(before);
  });

  it("a deliberate toggle retires a guide before a stale pointer release", () => {
    const before = native.width.mock.calls.length;
    beginSidebarResize();
    applyDragWidth(SNAP_THRESHOLD - 1);
    expect(sidebarMode()).toBe("default");
    toggleMode();
    cancelSidebarResize();
    finishSidebarResize(300);
    expect(native.width.mock.calls.length).toBe(before + 1);
    expect(sidebarMode()).toBe("hidden");
    expect(last()[1]).toBe(true);
    toggleMode();
  });
});

describe("the stored preference catching up with a toggle", () => {
  it("never bounces the column back to the shape it just left", () => {
    adoptMode("default");
    vi.useFakeTimers();
    native.width.mockClear();
    toggleMode();
    expect(sidebarMode()).toBe("hidden");
    expect(native.width.mock.calls.map((call) => call[1])).toEqual([true]);

    // The store still holds the old value, then reports the new one: neither
    // is a change of shape, so neither moves anything.
    adoptMode("default");
    adoptMode("hidden");
    expect(sidebarMode()).toBe("hidden");
    expect(native.width.mock.calls).toHaveLength(1);
    vi.useRealTimers();
  });

  it("ignores the report of a save already overtaken by the next toggle", () => {
    vi.useFakeTimers();
    toggleMode();
    toggleMode();
    const shape = sidebarMode();
    const sent = native.width.mock.calls.length;
    adoptMode(shape === "hidden" ? "default" : "hidden");
    adoptMode(shape);
    expect(sidebarMode()).toBe(shape);
    expect(native.width.mock.calls).toHaveLength(sent);
    vi.useRealTimers();
  });

  it("still follows a change made elsewhere, and a save whose report never came", () => {
    vi.useFakeTimers();
    toggleMode();
    const shape = sidebarMode();
    vi.advanceTimersByTime(2000);
    const other = shape === "hidden" ? "default" : "hidden";
    adoptMode(other);
    expect(sidebarMode()).toBe(other);
    expect((native.width.mock.calls.at(-1)?.slice(0, 2) as unknown as [number, boolean])[1]).toBe(
      false,
    );
    vi.useRealTimers();
  });
});
