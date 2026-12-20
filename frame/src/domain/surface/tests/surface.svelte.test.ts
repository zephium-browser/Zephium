import { beforeEach, describe, expect, it, vi } from "vitest";
const harness = vi.hoisted(() => ({
  listener: null as null | ((event: { payload: string }) => void),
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
    browserReturn: { listen: () => Promise.resolve(() => {}) },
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
    expect(await page.open("settings")).toBe("rejected");
    expect(page.navigationFailed()).toBe(true);
    harness.listener?.({ payload: "browser.settings" });
    expect(page.currentPage()).toBe("settings");
    expect(page.navigationFailed()).toBe(false);
    page.dispose();
  });
  it("reports a command that fails before admission", async () => {
    const page = await import("../surface.svelte");
    await page.init();
    harness.run.mockImplementationOnce(() => {
      throw new Error("unavailable");
    });
    expect(await page.open(null)).toBe("failed");
    expect(page.navigationFailed()).toBe(true);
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
    expect(await pending).toBe("failed");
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
  expect(await navigation).toBe("failed");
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
  it("returns Extensions to Settings when opened there, and to the page otherwise", async () => {
    const page = await import("../surface.svelte");
    await page.init();
    harness.listener?.({ payload: "browser.settings" });
    harness.listener?.({ payload: "browser.extensions" });
    await page.close();
    expect(harness.run).toHaveBeenLastCalledWith("browser.return");
    harness.listener?.({ payload: "browser.settings" });
    expect(page.currentPage()).toBe("settings");
    await page.close();
    expect(harness.run).toHaveBeenLastCalledWith("browser.return");

    // Settings opened over Work keeps Work as its own return target.
    harness.listener?.({ payload: "browser.work" });
    harness.listener?.({ payload: "browser.settings" });
    harness.listener?.({ payload: "browser.extensions" });
    await page.close();
    expect(harness.run).toHaveBeenLastCalledWith("browser.return");
    harness.listener?.({ payload: "browser.settings" });
    await page.close();
    expect(harness.run).toHaveBeenLastCalledWith("browser.work");

    // Direct Extensions still returns to the active webpage.
    harness.listener?.({ payload: "browser.return" });
    harness.listener?.({ payload: "browser.extensions" });
    await page.close();
    expect(harness.run).toHaveBeenLastCalledWith("browser.return");
    page.dispose();
  });
  it("returns to Work when the page was opened over it, and to Browse otherwise", async () => {
    const page = await import("../surface.svelte");
    await page.init();
    harness.listener?.({ payload: "browser.work" });
    harness.listener?.({ payload: "browser.settings" });
    await page.close();
    expect(harness.run).toHaveBeenLastCalledWith("browser.work");
    harness.listener?.({ payload: "browser.work" });
    harness.listener?.({ payload: "browser.return" });
    harness.listener?.({ payload: "browser.settings" });
    await page.close();
    expect(harness.run).toHaveBeenLastCalledWith("browser.return");
    page.dispose();
  });
});
