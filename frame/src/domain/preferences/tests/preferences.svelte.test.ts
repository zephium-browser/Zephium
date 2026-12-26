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
  it("can read the title bar on a cold start and retry failed initialization", async () => {
    const preferences = await import("../preferences.svelte");
    native.listen.mockRejectedValueOnce(new Error("not ready"));
    expect(await preferences.ensureRead("ui.windows-title-bar")).toBe(false);
    native.get.mockImplementation(async (key: string) =>
      key === "ui.windows-title-bar" ? "true" : null,
    );
    expect(await preferences.ensureRead("ui.windows-title-bar")).toBe(true);
    expect(preferences.value("ui.windows-title-bar")).toBe("true");
    preferences.dispose();
  });
  it("keeps a title bar event ahead of an older retry", async () => {
    const preferences = await import("../preferences.svelte");
    native.get.mockRejectedValue(new Error("unavailable"));
    await preferences.init();
    let finish!: (value: string) => void;
    native.get.mockReturnValueOnce(
      new Promise<string>((resolve) => {
        finish = resolve;
      }),
    );
    const read = preferences.ensureRead("ui.windows-title-bar");
    await vi.advanceTimersByTimeAsync(0);
    native.listener?.({ payload: "preference.ui.windows-title-bar=true" });
    finish("false");
    expect(await read).toBe(true);
    expect(preferences.value("ui.windows-title-bar")).toBe("true");
    preferences.dispose();
  });
  it("retries a timed-out title bar read before showing the saved preference", async () => {
    platform.IS_WINDOWS = true;
    const preferences = await import("../preferences.svelte");
    native.get.mockImplementation((key: string) =>
      key === "ui.windows-title-bar" ? new Promise(() => {}) : Promise.resolve(null),
    );
    const startup = preferences.init();
    await vi.advanceTimersByTimeAsync(2000);
    await startup;
    native.get.mockRejectedValueOnce(new Error("unavailable"));
    expect(await preferences.ensureRead("ui.windows-title-bar")).toBe(false);
    native.get.mockResolvedValueOnce("true");
    expect(await preferences.ensureRead("ui.windows-title-bar")).toBe(true);
    expect(preferences.value("ui.windows-title-bar")).toBe("true");
    expect(native.set).not.toHaveBeenCalled();
    preferences.dispose();
  });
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
