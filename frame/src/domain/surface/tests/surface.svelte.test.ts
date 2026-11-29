import { beforeEach, describe, expect, it, vi } from "vitest";
const harness = vi.hoisted(() => ({
  listener: null as null | ((event: { payload: string }) => void),
  returned: null as null | (() => void),
  run: vi.fn(),
  wait: vi.fn(),
}));
vi.mock("svelte", () => ({ flushSync: (callback: () => void) => callback() }));
vi.mock("$shared/ipc/bindings", async () => {
  const { mockBindings } = await import("$shared/testing/bindings");
  return mockBindings({ runCommand: harness.run });
});
vi.mock("$domain/operations/operations", () => ({ waitForDisposition: harness.wait }));
vi.mock("$shared/ipc/native-events", () => ({
  events: {
    browserReturn: {
      listen: (listener: () => void) => {
        harness.returned = listener;
        return Promise.resolve(() => {});
      },
    },
    uiCommand: {
      listen: (listener: typeof harness.listener) => {
        harness.listener = listener;
        return Promise.resolve(() => {});
      },
    },
  },
}));
describe("browser destination failures", () => {
  beforeEach(() => {
    vi.resetModules();
    harness.listener = null;
    harness.run.mockReset();
    harness.wait.mockReset();
  });
  it("clears an earlier rejection when the native menu confirms Settings", async () => {
    const page = await import("../surface.svelte");
    await page.init();
    harness.run.mockResolvedValue({ accepted: false, operation_id: null });
    await page.open("settings");
    expect(page.navigationFailed()).toBe(true);
    harness.listener?.({ payload: "browser.settings" });
    expect(page.currentPage()).toBe("settings");
    expect(page.navigationFailed()).toBe(false);
    page.dispose();
  });
  it("does not replace a newer successful navigation with an old rejection", async () => {
    const page = await import("../surface.svelte");
    await page.init();
    let reject!: (error: Error) => void;
    harness.run.mockReturnValue(
      new Promise((_resolve, failure) => {
        reject = failure;
      }),
    );
    const pending = page.open("settings");
    harness.listener?.({ payload: "browser.settings" });
    reject(new Error("old request failed"));
    await pending;
    expect(page.currentPage()).toBe("settings");
    expect(page.navigationFailed()).toBe(false);
    page.dispose();
  });
});

it("shares initialization and does not report a disposed navigation as a new failure", async () => {
  const page = await import("../surface.svelte");
  const initializing = page.init();
  expect(page.init()).toBe(initializing);
  await initializing;
  harness.run.mockImplementation(() => new Promise(() => {}));
  const navigation = page.open("settings");
  page.dispose();
  await navigation;
  expect(page.currentPage()).toBeNull();
  expect(page.navigationFailed()).toBe(false);
});

describe("closing a page", () => {
  beforeEach(() => {
    vi.resetModules();
    harness.listener = null;
    harness.run.mockReset();
    harness.run.mockResolvedValue({ accepted: true, operation_id: null });
  });
  it("ignores the retired Work route and returns to the underlying browser", async () => {
    const page = await import("../surface.svelte");
    await page.init();
    harness.listener?.({ payload: "browser.work" });
    expect(page.currentPage()).toBeNull();
    harness.listener?.({ payload: "browser.settings" });
    await page.close();
    expect(harness.run).toHaveBeenLastCalledWith("browser.return");
    page.dispose();
  });
});

describe("returning from a page", () => {
  beforeEach(() => {
    vi.resetModules();
    harness.listener = null;
    harness.returned = null;
  });
  it("holds the return pending from the chrome restore until native confirms it", async () => {
    const page = await import("../surface.svelte");
    await page.init();
    harness.listener?.({ payload: "browser.history" });
    harness.returned?.();
    expect(page.currentPage()).toBeNull();
    expect(page.returnPending()).toBe(true);
    harness.listener?.({ payload: "browser.return" });
    expect(page.returnPending()).toBe(false);
    harness.returned?.();
    harness.listener?.({ payload: "browser.return-failed" });
    expect(page.returnPending()).toBe(false);
    page.dispose();
  });
  it("lets a lost confirmation go after a bounded wait", async () => {
    vi.useFakeTimers();
    try {
      const page = await import("../surface.svelte");
      await page.init();
      harness.returned?.();
      expect(page.returnPending()).toBe(true);
      vi.advanceTimersByTime(5000);
      expect(page.returnPending()).toBe(false);
      page.dispose();
    } finally {
      vi.useRealTimers();
    }
  });
});
