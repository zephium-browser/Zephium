import { beforeEach, describe, expect, it, vi } from "vitest";

const native = vi.hoisted(() => {
  let listener: ((event: { payload: string }) => void) | undefined;
  const stop = vi.fn();
  const listen = vi.fn((next: (event: { payload: string }) => void) => {
    listener = next;
    return Promise.resolve(stop);
  });

  return {
    listen,
    stop,
    emit(command: string) {
      listener?.({ payload: command });
    },
    reset() {
      listener = undefined;
      listen.mockClear();
      stop.mockClear();
    },
  };
});

vi.mock("$shared/ipc/native-events", () => ({
  events: {
    uiCommand: {
      listen: native.listen,
    },
  },
}));

describe("trusted UI command state", () => {
  beforeEach(() => {
    vi.resetModules();
    native.reset();
  });

  it("keeps a bookmark invalidation separate from the last UI command", async () => {
    const ui = await import("../ui-commands.svelte");
    await ui.init();
    native.emit("bookmark.added=one");
    native.emit("bookmark.changed");
    expect(ui.uiCommand()).toEqual({ id: "bookmark.added=one", seq: 1 });
    expect(ui.bookmarkChanges()).toBe(1);
    native.emit("bookmark.changed");
    native.emit("find.show");
    expect(ui.uiCommand()).toEqual({ id: "find.show", seq: 2 });
    expect(ui.bookmarkChanges()).toBe(2);
    ui.dispose();
    native.emit("bookmark.changed");
    expect(ui.bookmarkChanges()).toBe(2);
  });

  it.each(["ready", "registering"])("retires the %s listener's last command", async (phase) => {
    const ui = await import("../ui-commands.svelte");
    const start = ui.init();
    if (phase === "ready") await start;
    native.emit("split.choose");
    expect(ui.uiCommand()).toEqual({ id: "split.choose", seq: 1 });
    ui.dispose();
    await start;
    native.emit("find.show");
    expect(native.stop).toHaveBeenCalledOnce();
    expect(ui.uiCommand()).toEqual({ id: "", seq: 0 });

    await ui.init();
    expect(ui.uiCommand()).toEqual({ id: "", seq: 0 });
    native.emit("split.choose");
    expect(ui.uiCommand()).toEqual({ id: "split.choose", seq: 2 });
    ui.dispose();
  });

  it("publishes repeated split-selection requests with distinct sequences", async () => {
    const ui = await import("../ui-commands.svelte");
    const first = ui.init();
    const second = ui.init();

    expect(first).toBe(second);
    await first;
    expect(native.listen).toHaveBeenCalledOnce();

    native.emit("split.choose");
    expect(ui.uiCommand()).toEqual({ id: "split.choose", seq: 1 });

    native.emit("split.choose");
    expect(ui.uiCommand()).toEqual({ id: "split.choose", seq: 2 });

    ui.dispose();
    ui.dispose();
    expect(native.stop).toHaveBeenCalledOnce();
  });
});
