import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
const native = vi.hoisted(() => ({
  get: vi.fn(),
  shortcuts: vi.fn(),
  set: vi.fn(),
  settle: vi.fn(),
  stop: vi.fn(),
  listener: null as null | ((event: { payload: string }) => void),
  listen: vi.fn(),
}));
vi.mock("$shared/ipc/bindings", async () => {
  const { mockBindings } = await import("$shared/testing/bindings");
  return mockBindings({
    settingGet: native.get,
    settingSet: native.set,
    searchShortcutDefaults: native.shortcuts,
  });
});
const platform = vi.hoisted(() => ({ IS_MAC: false, IS_WINDOWS: false }));
vi.mock("$shared/platform", async (original) => ({
  ...(await original<object>()),
  get IS_MAC() {
    return platform.IS_MAC;
  },
  get IS_WINDOWS() {
    return platform.IS_WINDOWS;
  },
}));
vi.mock("$domain/operations", () => ({ settle: native.settle }));
vi.mock("$shared/ipc/native-events", () => ({ events: { uiCommand: { listen: native.listen } } }));
beforeEach(() => {
  vi.resetModules();
  vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout", "Date", "performance"] });
  vi.resetAllMocks();
  platform.IS_MAC = false;
  platform.IS_WINDOWS = false;
  native.listener = null;
  native.listen.mockImplementation((listener: typeof native.listener) => {
    native.listener = listener;
    return Promise.resolve(native.stop);
  });
  native.get.mockResolvedValue(null);
  native.shortcuts.mockResolvedValue([]);
  native.set.mockResolvedValue({ accepted: true, operation_id: "0000000000000001" });
  native.settle.mockResolvedValue({ outcome: "deferred", disposition: null });
});
afterEach(() => vi.useRealTimers());
describe("preference observation lifecycle", () => {
  it.each([null, "continue", "pages", "new-tab"])(
    "defaults startup to a new tab while preserving the stored choice %s",
    async (choice) => {
      native.get.mockImplementation(async (key: string) =>
        key === "tabs.startup" ? choice : null,
      );
      const preferences = await import("../preferences.svelte");
      await preferences.init();
      expect(preferences.value("tabs.startup")).toBe(choice ?? "new-tab");
      expect(native.set).not.toHaveBeenCalled();
      preferences.dispose();
    },
  );
  it("initializes once and keeps a live update ahead of an older startup read", async () => {
    const preferences = await import("../preferences.svelte");
    let finish!: (value: string) => void;
    native.get.mockImplementation((key: string) =>
      key === "ui.accent"
        ? new Promise((resolve) => {
            finish = resolve;
          })
        : Promise.resolve(null),
    );
    const first = preferences.init();
    expect(preferences.init()).toBe(first);
    await vi.advanceTimersByTimeAsync(0);
    native.listener?.({ payload: "preference.ui.accent=sage" });
    native.listener?.({ payload: "preference.privacy.smartscreen=false" });
    finish("sky");
    await first;
    expect(native.listen).toHaveBeenCalledOnce();
    expect(preferences.value("ui.accent")).toBe("sage");
    expect(preferences.value("privacy.smartscreen")).toBe("false");
    preferences.dispose();
    expect(native.stop).toHaveBeenCalledOnce();
  });
  it.each(["IS_MAC", "IS_WINDOWS"] as const)(
    "starts every startup read at once when %s",
    async (host) => {
      platform[host] = true;
      const preferences = await import("../preferences.svelte");
      const releases: (() => void)[] = [];
      const hold = <T>(value: T) =>
        new Promise<T>((resolve) => releases.push(() => resolve(value)));
      native.shortcuts.mockImplementation(() => hold([]));
      native.get.mockImplementation(() => hold(null));
      const startup = preferences.init();
      await vi.advanceTimersByTimeAsync(0);
      expect(native.shortcuts).toHaveBeenCalledOnce();
      expect(releases.length).toBeGreaterThan(8);
      expect(native.get).toHaveBeenCalledTimes(releases.length - 1);
      for (const release of releases) release();
      await startup;
      preferences.dispose();
    },
  );
  it("limits native startup reads and reuses a free slot while another read is held", async () => {
    const preferences = await import("../preferences.svelte");
    const releases: (() => void)[] = [];
    let outstanding = 0;
    let peak = 0;
    function hold<T>(value: T) {
      outstanding++;
      peak = Math.max(peak, outstanding);
      return new Promise<T>((resolve) => {
        releases.push(() => {
          outstanding--;
          resolve(value);
        });
      });
    }
    native.shortcuts.mockImplementation(() => hold([]));
    native.get.mockImplementation(() => hold(null));
    const startup = preferences.init();
    await vi.advanceTimersByTimeAsync(0);
    expect(outstanding).toBe(8);
    expect(native.get).toHaveBeenCalledTimes(7);
    releases.splice(1, 1)[0]!();
    await vi.advanceTimersByTimeAsync(0);
    expect(native.get).toHaveBeenCalledTimes(8);
    expect(outstanding).toBe(8);
    expect(peak).toBe(8);

    native.get.mockImplementation(async (key: string) =>
      key === "privacy.smartscreen" ? "false" : null,
    );
    for (const release of releases) release();
    await startup;
    expect(preferences.value("privacy.smartscreen")).toBe("false");
    preferences.dispose();
  });
  it("shares a deadline across reads started at different times", async () => {
    const preferences = await import("../preferences.svelte");
    const pending = new Map<string, (value: string) => void>();
    native.get.mockImplementation(
      (key: string) => new Promise<string>((resolve) => pending.set(key, resolve)),
    );
    const startup = preferences.init();
    const finished = vi.fn();
    void startup.then(finished);
    await vi.advanceTimersByTimeAsync(1000);
    expect(native.get).toHaveBeenCalledTimes(8);
    pending.get("appearance")!("dark");
    await vi.advanceTimersByTimeAsync(0);
    expect(native.get).toHaveBeenCalledTimes(9);
    expect(finished).not.toHaveBeenCalled();

    await vi.advanceTimersByTimeAsync(1000);
    expect(finished).toHaveBeenCalledOnce();
    expect(vi.getTimerCount()).toBe(0);
    expect(preferences.value("appearance")).toBe("dark");
    pending.get("ui.accent")!("sky");
    await vi.advanceTimersByTimeAsync(0);
    expect(native.get).toHaveBeenCalledTimes(9);
    expect(preferences.value("ui.accent")).toBe("graphite");
    preferences.dispose();
  });
  it("stops startup reads on disposal and ignores replies from that generation", async () => {
    const preferences = await import("../preferences.svelte");
    const pending = new Map<string, (value: string) => void>();
    native.get.mockImplementation(
      (key: string) => new Promise<string>((resolve) => pending.set(key, resolve)),
    );
    const first = preferences.init();
    await vi.advanceTimersByTimeAsync(0);
    expect(native.get).toHaveBeenCalledTimes(8);
    preferences.dispose();
    await first;
    expect(native.stop).toHaveBeenCalledOnce();
    expect(vi.getTimerCount()).toBe(0);
    expect(native.get).toHaveBeenCalledTimes(8);

    native.get.mockImplementation(async (key: string) => (key === "ui.accent" ? "sage" : null));
    await preferences.init();
    const calls = native.get.mock.calls.length;
    for (const reply of pending.values()) reply("sky");
    await vi.advanceTimersByTimeAsync(0);
    expect(native.get).toHaveBeenCalledTimes(calls);
    expect(preferences.value("ui.accent")).toBe("sage");
    preferences.dispose();
  });
  it("can retry a timed-out read without accepting an old answer or overwriting a live change", async () => {
    platform.IS_WINDOWS = true;
    const preferences = await import("../preferences.svelte");
    const key = "tabs.new-position";
    let startupReply!: (value: string) => void;
    native.get.mockImplementation((name: string) =>
      name === key
        ? new Promise<string>((resolve) => {
            startupReply = resolve;
          })
        : Promise.resolve(null),
    );
    const startup = preferences.init();
    await vi.advanceTimersByTimeAsync(2000);
    await startup;
    expect(preferences.unread(key)).toBe(true);
    expect(preferences.unread("tabs.automatic-pip")).toBe(false);
    startupReply("after-current");
    await vi.advanceTimersByTimeAsync(0);
    expect(preferences.unread(key)).toBe(true);

    native.get.mockImplementationOnce(() => new Promise(() => {}));
    const failed = preferences.retryRead(key);
    expect(preferences.retrying(key)).toBe(true);
    expect(preferences.retryRead(key)).toBe(failed);
    expect(native.get.mock.calls.filter(([name]) => name === key)).toHaveLength(2);
    await vi.advanceTimersByTimeAsync(2000);
    await failed;
    expect(preferences.unread(key)).toBe(true);
    let resolve!: (value: string) => void;
    native.get.mockImplementationOnce(
      () =>
        new Promise<string>((done) => {
          resolve = done;
        }),
    );
    const retry = preferences.retryRead(key);
    native.listener?.({ payload: "preference.tabs.new-position=after-current" });
    resolve("end");
    await retry;
    expect(preferences.unread(key)).toBe(false);
    expect(preferences.value(key)).toBe("after-current");
    native.get.mockClear();
    await preferences.retryRead(key);
    expect(native.get).not.toHaveBeenCalled();
    expect(native.set).not.toHaveBeenCalled();
    preferences.dispose();
    expect(vi.getTimerCount()).toBe(0);
  });

  it("retries a missing shortcut catalogue without rereading the saved setting", async () => {
    const preferences = await import("../preferences.svelte");
    native.shortcuts.mockRejectedValueOnce(new Error("offline"));
    await preferences.init();
    const key = "search.shortcuts";
    expect(preferences.unread(key)).toBe(true);
    native.get.mockClear();
    let reply!: (entries: unknown[]) => void;
    native.shortcuts.mockImplementationOnce(
      () => new Promise<unknown[]>((resolve) => (reply = resolve)),
    );
    const task = preferences.retryRead(key);
    expect(preferences.retryRead(key)).toBe(task);
    expect(preferences.retrying(key)).toBe(true);
    native.listener?.({ payload: "preference.search.shortcuts=[]" });
    expect(preferences.unread(key)).toBe(false);
    reply([{ id: "late" }]);
    await task;
    expect(preferences.searchShortcuts()).toEqual([]);
    expect(native.get).not.toHaveBeenCalled();
    expect(native.shortcuts).toHaveBeenCalledTimes(2);
    expect(native.set).not.toHaveBeenCalled();
    preferences.dispose();
  });

  it("a late catalogue cannot complete a newer document's read", async () => {
    const preferences = await import("../preferences.svelte");
    const key = "search.shortcuts";
    native.shortcuts.mockRejectedValue(new Error("offline"));
    await preferences.init();
    let finish!: (entries: unknown[]) => void;
    native.shortcuts.mockImplementationOnce(
      () => new Promise<unknown[]>((resolve) => (finish = resolve)),
    );
    const old = preferences.retryRead(key);
    expect(preferences.retrying(key)).toBe(true);
    preferences.dispose();
    await old;
    await preferences.init();
    finish([{ id: "late" }]);
    await vi.advanceTimersByTimeAsync(0);
    expect(preferences.unread(key)).toBe(true);
    expect(preferences.searchShortcuts()).toEqual([]);
    native.shortcuts.mockResolvedValueOnce(null);
    await preferences.retryRead(key);
    expect(preferences.unread(key)).toBe(true);
    // Reset needs the persisted value, even if the display catalogue is offline.
    expect(await preferences.resetAll()).toBe(true);
    expect(native.set).not.toHaveBeenCalled();
    preferences.dispose();
    expect(vi.getTimerCount()).toBe(0);
  });

  it("retires a retry with its document", async () => {
    const preferences = await import("../preferences.svelte");
    const key = "tabs.automatic-pip";
    native.get.mockImplementation(async (name: string) => {
      if (name === key) throw new Error("transport");
      return null;
    });
    await preferences.init();
    expect(preferences.unread(key)).toBe(true);
    let finish!: (value: string) => void;
    native.get.mockImplementationOnce(
      () =>
        new Promise<string>((resolve) => {
          finish = resolve;
        }),
    );
    const retry = preferences.retryRead(key);
    preferences.dispose();
    await retry;
    await preferences.init();
    finish("false");
    await vi.advanceTimersByTimeAsync(0);
    expect(preferences.unread(key)).toBe(true);
    native.get.mockResolvedValueOnce(null);
    await preferences.retryRead(key);
    expect(preferences.unread(key)).toBe(false);
    expect(preferences.value(key)).toBe("true");
    preferences.dispose();
  });

  it("cannot leave a hung readback pending forever", async () => {
    const preferences = await import("../preferences.svelte");
    await preferences.init();
    native.get.mockImplementation(() => new Promise(() => {}));
    const pending = preferences.set("ui.accent", "sky");
    await vi.advanceTimersByTimeAsync(1500);
    await pending;
    expect(preferences.saving()).toBe(false);
    expect(preferences.saveFailed()).toBe(true);
    expect(preferences.value("ui.accent")).toBe("graphite");
    preferences.dispose();
    expect(vi.getTimerCount()).toBe(0);
  });
  it("cancels readback observation on disposal without overwriting the next generation", async () => {
    const preferences = await import("../preferences.svelte");
    await preferences.init();
    let finish!: (value: string) => void;
    native.get.mockImplementation(
      () =>
        new Promise((resolve) => {
          finish = resolve;
        }),
    );
    const pending = preferences.set("ui.accent", "sky");
    await Promise.resolve();
    preferences.dispose();
    await pending;
    native.get.mockResolvedValue(null);
    await preferences.init();
    finish("sky");
    await Promise.resolve();
    expect(preferences.value("ui.accent")).toBe("graphite");
    expect(preferences.saveFailed()).toBe(false);
    preferences.dispose();
  });
  it("uses confirmed readback when the event was missed, without replacing a newer event", async () => {
    const preferences = await import("../preferences.svelte");
    await preferences.init();
    native.get.mockResolvedValue("sky");
    await preferences.set("ui.accent", "sky");
    expect(preferences.value("ui.accent")).toBe("sky");
    native.get.mockImplementation(async () => {
      native.listener?.({ payload: "preference.ui.accent=rose" });
      return "sage";
    });
    await preferences.set("ui.accent", "sage");
    expect(preferences.value("ui.accent")).toBe("rose");
    preferences.dispose();
  });
});

it("persists shortcut settings and preserves equals signs in live URL templates", async () => {
  const preferences = await import("../preferences.svelte");
  await preferences.init();
  const stored = JSON.stringify([
    {
      id: "custom:example",
      name: "Example",
      keywords: ["ex"],
      domain: "example.com",
      search_url: "https://example.com/?q={query}&mode=all",
      home_url: "https://example.com/",
      enabled: true,
      suggestions: null,
    },
  ]);
  native.get.mockImplementation(async (key: string) =>
    key === "search.shortcuts" ? stored : null,
  );
  await preferences.set("search.shortcuts", stored);
  expect(preferences.saveFailed()).toBe(false);
  expect(preferences.searchShortcuts()[0]?.search_url).toBe(
    "https://example.com/?q={query}&mode=all",
  );
  native.listener?.({
    payload: `preference.search.shortcuts=${stored.replace('"enabled":true', '"enabled":false')}`,
  });
  expect(preferences.searchShortcuts()[0]?.enabled).toBe(false);
  expect(preferences.searchShortcuts()[0]?.search_url).toContain("&mode=all");
  preferences.dispose();
  await preferences.init();
  expect(preferences.searchShortcuts()[0]?.id).toBe("custom:example");
  preferences.dispose();
});

describe("new-tab section reset", () => {
  it.each(["resetNewTab", "resetAll"] as const)(
    "%s checks an unread destination before treating the fallback as saved",
    async (reset) => {
      const storage = new Map([["tabs.new-page", "https://example.com/start"]]);
      let offline = true;
      native.get.mockImplementation(async (key: string) => {
        if (key === "tabs.new-page" && offline) throw new Error("offline");
        return storage.get(key) ?? null;
      });
      native.set.mockImplementation(async (key: string, value: string) => {
        storage.set(key, value);
        return { accepted: true, operation_id: "0000000000000001" };
      });
      const preferences = await import("../preferences.svelte");
      await preferences.init();
      native.get.mockClear();
      expect(await preferences[reset]()).toBe(false);
      expect(native.get).toHaveBeenCalledExactlyOnceWith("tabs.new-page");
      expect(native.set).not.toHaveBeenCalled();
      offline = false;
      expect(await preferences[reset]()).toBe(true);
      expect(native.set).toHaveBeenCalledExactlyOnceWith("tabs.new-page", "");
      expect(storage.get("tabs.new-page")).toBe("");
      preferences.dispose();
    },
  );

  it("only checks settings in the requested section before starting writes", async () => {
    let clock = "false";
    native.set.mockImplementation(async (_key: string, value: string) => {
      clock = value;
      return { accepted: true, operation_id: "0000000000000001" };
    });
    native.get.mockImplementation(async (key: string) => {
      if (key === "tabs.home") throw new Error("unavailable");
      if (key === "ui.newtab-clock") return clock;
      return null;
    });
    const preferences = await import("../preferences.svelte");
    await preferences.init();
    native.get.mockClear();
    expect(await preferences.resetAll()).toBe(false);
    expect(native.set).not.toHaveBeenCalled();
    native.get.mockClear();
    expect(await preferences.resetNewTab()).toBe(true);
    expect(native.set).toHaveBeenCalledExactlyOnceWith("ui.newtab-clock", "true");
    expect(native.get).toHaveBeenCalledExactlyOnceWith("ui.newtab-clock");
    preferences.dispose();
  });

  it.each(["resetNewTab", "resetAll"] as const)(
    "%s waits for the destination read already started by a row",
    async (reset) => {
      const key = "tabs.new-page";
      native.get.mockImplementation(async (name: string) => {
        if (name === key) throw new Error("offline");
        return null;
      });
      const preferences = await import("../preferences.svelte");
      await preferences.init();
      let finish!: (value: string) => void;
      const read = new Promise<string>((resolve) => {
        finish = resolve;
      });
      native.get.mockClear().mockReturnValueOnce(read).mockResolvedValue("");
      const row = preferences.retryRead(key);
      const resetting = preferences[reset]();
      await vi.advanceTimersByTimeAsync(0);
      expect(native.get).toHaveBeenCalledExactlyOnceWith(key);
      expect(native.set).not.toHaveBeenCalled();

      finish("https://example.com/start");
      await row;
      expect(await resetting).toBe(true);
      expect(native.set).toHaveBeenCalledExactlyOnceWith(key, "");
      expect(preferences.retrying(key)).toBe(false);
      preferences.dispose();
      expect(vi.getTimerCount()).toBe(0);
    },
  );

  it("aborts reset when a shared row retry fails", async () => {
    const key = "tabs.new-page";
    native.get.mockImplementation(async (name: string) => {
      if (name === key) throw new Error("offline");
      return null;
    });
    const preferences = await import("../preferences.svelte");
    await preferences.init();
    native.get.mockClear().mockRejectedValueOnce(new Error("offline"));
    const row = preferences.retryRead(key);
    const resetting = preferences.resetAll();
    await row;
    expect(await resetting).toBe(false);
    expect(native.get).toHaveBeenCalledExactlyOnceWith(key);
    expect(native.set).not.toHaveBeenCalled();
    expect(preferences.unread(key)).toBe(true);
    preferences.dispose();
  });

  it("stops a reset if its document goes away during a read", async () => {
    native.get.mockImplementation(async (key: string) => {
      if (key === "tabs.new-page") throw new Error("unavailable");
      return null;
    });
    const preferences = await import("../preferences.svelte");
    await preferences.init();
    native.get.mockImplementationOnce(() => new Promise(() => {}));
    const reset = preferences.resetNewTab();
    preferences.dispose();
    expect(await reset).toBe(false);
    expect(native.set).not.toHaveBeenCalled();
    expect(vi.getTimerCount()).toBe(0);
  });

  it("clears the destination and appearance settings through confirmed persistence", async () => {
    const stored: Record<string, string> = {
      "tabs.new-page": "https://example.com/start",
      "ui.newtab-clock": "false",
      "tabs.home": "https://home.example/",
    };
    native.get.mockImplementation(async (key: string) => stored[key] ?? null);
    native.set.mockImplementation(async (key: string, value: string) => {
      stored[key] = value;
      return { accepted: true, operation_id: "0000000000000001" };
    });
    const preferences = await import("../preferences.svelte");
    await preferences.init();
    expect(await preferences.resetNewTab()).toBe(true);
    expect(preferences.value("tabs.new-page")).toBe("");
    expect(preferences.value("ui.newtab-clock")).toBe("true");
    expect(stored["tabs.new-page"]).toBe("");
    expect(stored["ui.newtab-clock"]).toBe("true");
    expect(stored["tabs.home"]).toBe("https://home.example/");
    preferences.dispose();
  });

  it("does not write when all new-tab settings are already at defaults", async () => {
    const preferences = await import("../preferences.svelte");
    await preferences.init();
    expect(await preferences.resetNewTab()).toBe(true);
    expect(native.set).not.toHaveBeenCalled();
    preferences.dispose();
  });

  it.each(["rejected", "unconfirmed"])(
    "reports a %s reset without claiming success",
    async (failure) => {
      native.get.mockImplementation(async (key: string) =>
        key === "tabs.new-page" ? "https://example.com/start" : null,
      );
      if (failure === "rejected")
        native.settle.mockResolvedValue({ outcome: "rejected", disposition: null });
      const preferences = await import("../preferences.svelte");
      await preferences.init();
      const reset = preferences.resetNewTab();
      await vi.advanceTimersByTimeAsync(1600);
      expect(await reset).toBe(false);
      expect(preferences.value("tabs.new-page")).toBe("https://example.com/start");
      preferences.dispose();
    },
  );
});
