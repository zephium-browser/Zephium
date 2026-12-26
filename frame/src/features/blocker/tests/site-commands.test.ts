import { beforeEach, expect, it, vi } from "vitest";

const native = vi.hoisted(() => ({
  status: vi.fn(),
  isActive: vi.fn(),
  start: vi.fn(),
  finish: vi.fn(),
  show: vi.fn(),
  expand: vi.fn(),
}));

vi.mock("$domain/blocker", () => ({
  blocker: { status: native.status },
  blockerSites: {},
  hiding: {
    isActive: native.isActive,
    start: native.start,
    finish: native.finish,
    episode: () => native.start.mock.calls.length + native.finish.mock.calls.length,
  },
}));
vi.mock("$shared/i18n/messages", () => ({ panel_load_failed: () => "Could not load view" }));
vi.mock("$session/notice.svelte", () => ({ show: native.show }));
const fail = () => Promise.reject(new Error("chunk unavailable"));
vi.mock("$session/sidebar-mode.svelte", () => ({ expandBriefly: native.expand }));

const context = { profile: "profile", tab: "tab", site: "example.com", revision: "1" };
const load = () => import("../lib/site-commands");

beforeEach(() => {
  vi.resetModules();
  vi.clearAllMocks();
  native.status.mockReturnValue({ site: { context } });
  native.isActive.mockReturnValue(false);
  native.start.mockResolvedValue(true);
  native.expand.mockImplementation(() => vi.fn());
});

it("holds the column open for the whole hiding episode, not just its start", async () => {
  const { hideElements } = await load();
  const restore = vi.fn();
  native.expand.mockReturnValueOnce(restore);
  let end!: () => void;
  native.start.mockImplementationOnce(async (_site: unknown, onEnd: () => void) => {
    end = onEnd;
    return true;
  });

  await hideElements();

  expect(native.expand).toHaveBeenCalledOnce();
  expect(native.start).toHaveBeenCalledExactlyOnceWith(context, expect.any(Function));
  expect(restore).not.toHaveBeenCalled();
  end();
  expect(restore).toHaveBeenCalledOnce();
});

it("asking again while a hiding episode holds the column neither restarts it nor gives it back", async () => {
  const { hideElements } = await load();
  const restore = vi.fn();
  native.expand.mockReturnValueOnce(restore);
  let end!: () => void;
  native.start.mockImplementationOnce(async (_site: unknown, onEnd: () => void) => {
    end = onEnd;
    return true;
  });
  await hideElements();

  await hideElements();

  expect(native.start).toHaveBeenCalledOnce();
  expect(native.expand).toHaveBeenCalledOnce();
  expect(restore).not.toHaveBeenCalled();
  end();
  expect(restore).toHaveBeenCalledOnce();
});

it("leaves a hiding session started elsewhere alone", async () => {
  const { hideElements } = await load();
  native.isActive.mockReturnValue(true);

  await hideElements();

  expect(native.expand).not.toHaveBeenCalled();
  expect(native.start).not.toHaveBeenCalled();
});

it("gives the column back when a start does not begin, and can hold it again after", async () => {
  const { hideElements } = await load();
  const restore = vi.fn();
  native.expand.mockReturnValueOnce(restore);
  native.start.mockResolvedValueOnce(false);

  await hideElements();
  expect(restore).toHaveBeenCalledOnce();

  const again = vi.fn();
  native.expand.mockReturnValueOnce(again);
  native.start.mockResolvedValueOnce(false);
  await hideElements();
  expect(again).toHaveBeenCalledOnce();
});

it("does nothing without a page", async () => {
  const { hideElements } = await load();
  native.status.mockReturnValue({ site: null });

  await hideElements();

  expect(native.expand).not.toHaveBeenCalled();
  expect(native.start).not.toHaveBeenCalled();
});

it("ends hiding and reports a failed bar import", async () => {
  const { hideElements, loadForHiding } = await load();
  await hideElements();
  native.isActive.mockReturnValue(true);
  expect(await loadForHiding(fail)).toBeNull();
  expect(native.finish).toHaveBeenCalledOnce();
  expect(native.show).toHaveBeenCalledWith("Could not load view");
});

it("does not end a newer episode when the old bar fails to load", async () => {
  const { hideElements, loadForHiding } = await load();
  await hideElements();
  const pending = loadForHiding(fail);
  native.start.mock.calls[0]![1]();
  await hideElements();
  native.isActive.mockReturnValue(true);
  expect(await pending).toBeNull();
  expect(native.finish).not.toHaveBeenCalled();
  expect(native.show).not.toHaveBeenCalled();
});

it("ignores a late success and cleanup belonging to a replaced picker", async () => {
  const { hideElements, finishOnLeave, loadForHiding } = await load();
  await hideElements();
  const finish = finishOnLeave();
  const pending = loadForHiding(async () => ({ default: "old" }));
  native.start.mock.calls[0]![1]();
  await hideElements();
  native.isActive.mockReturnValue(true);
  finish();
  expect(await pending).toBeNull();
  expect(native.finish).not.toHaveBeenCalled();
  expect(native.show).not.toHaveBeenCalled();
});

it.each(["success", "failure"])(
  "ignores a late bar %s and cleanup across two ProtectionMenu sessions",
  async (outcome) => {
    const { finishOnLeave, loadForHiding } = await load();
    // ProtectionMenu calls hiding.start directly, without holding the column.
    await native.start(context);
    native.isActive.mockReturnValue(true);
    const leave = finishOnLeave();
    let release!: () => void;
    const ready = new Promise<void>((resolve) => {
      release = resolve;
    });
    const pending = loadForHiding(async () => {
      await ready;
      if (outcome === "failure") throw new Error("chunk unavailable");
      return { default: "old" };
    });

    native.finish();
    await native.start({ ...context, tab: "next" });
    expect(native.expand).not.toHaveBeenCalled();
    leave();
    expect(native.finish).toHaveBeenCalledOnce();
    release();
    expect(await pending).toBeNull();
    expect(native.finish).toHaveBeenCalledOnce();
    expect(native.show).not.toHaveBeenCalled();
    expect(await loadForHiding(async () => ({ default: "current" }))).toBe("current");
  },
);
