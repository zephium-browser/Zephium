import { afterEach, expect, test, vi } from "vitest";
import type { ZoomCall, ZoomResponse } from "$shared/ipc/bindings";
import { ZoomLevelsSession } from "$domain/zoom";

const native = vi.hoisted(() => ({
  call: vi.fn<(profile: string, call: ZoomCall) => Promise<ZoomResponse>>(),
}));
vi.mock("$shared/ipc/bindings", () => ({ commands: { zoomCall: native.call } }));

afterEach(() => vi.resetAllMocks());

test.each(["forget", "forget_all"] as const)(
  "a failed %s refreshes successful partial changes and keeps the failure visible",
  async (kind) => {
    const kept = { site: "kept.example", percent: 150 };
    native.call
      .mockResolvedValueOnce({
        kind: "levels",
        levels: [kept, { site: "gone.example", percent: 125 }],
      })
      .mockResolvedValueOnce({ kind: "error", error: "unavailable" })
      .mockResolvedValueOnce({ kind: "levels", levels: [kept] });
    const session = new ZoomLevelsSession("profile");
    await session.load();
    const success = await (kind === "forget"
      ? session.forget("gone.example")
      : session.forgetAll());
    expect(success).toBe(false);
    expect(session.unavailable).toBe(true);
    expect(session.busy).toBe(false);
    expect(session.levels).toEqual([kept]);
    expect(native.call).toHaveBeenLastCalledWith("profile", { kind: "levels" });
    session.dispose();
  },
);

test("disposing before dispatch drops a queued reset and any later calls", async () => {
  const session = new ZoomLevelsSession("old");
  native.call.mockResolvedValue({ kind: "levels", levels: [] });
  const queued = session.forgetAll();
  session.dispose();
  expect(await queued).toBe(false);
  expect(await session.forget("old.example")).toBe(false);
  expect(await session.load()).toBe(false);
  expect(native.call).not.toHaveBeenCalled();
});

test("a timeout allows one reload and ignores the earlier result", async () => {
  const session = new ZoomLevelsSession("profile");
  vi.useFakeTimers();
  try {
    let finish!: (value: ZoomResponse) => void;
    native.call.mockReturnValueOnce(new Promise((resolve) => (finish = resolve)));
    const pending = session.load();
    await vi.advanceTimersByTimeAsync(8000);
    expect(await pending).toBe(false);
    expect(session.unavailable).toBe(true);
    native.call.mockResolvedValueOnce({
      kind: "levels",
      levels: [{ site: "new.example", percent: 80 }],
    });
    const retry = session.load();
    expect(await session.load()).toBe(false);
    expect(await retry).toBe(true);
    finish({ kind: "levels", levels: [{ site: "old.example", percent: 125 }] });
    await vi.advanceTimersByTimeAsync(0);
    expect(session.levels).toEqual([{ site: "new.example", percent: 80 }]);
    expect(session.unavailable).toBe(false);
    expect(native.call).toHaveBeenCalledTimes(2);
  } finally {
    session.dispose();
    vi.useRealTimers();
  }
});

test.each([
  null,
  { kind: "levels", levels: null },
  { kind: "levels", levels: [null] },
  {
    kind: "levels",
    levels: [
      { site: "a.example", percent: 80 },
      { site: "a.example", percent: 125 },
    ],
  },
  { kind: "levels", levels: [{ site: "a.example", percent: -1 }] },
])("an invalid reply leaves the current levels available for retry (%j)", async (bad) => {
  const session = new ZoomLevelsSession("profile");
  const site = { site: "kept.example", percent: 90 };
  native.call
    .mockResolvedValueOnce({ kind: "levels", levels: [site] })
    .mockResolvedValueOnce(bad as unknown as ZoomResponse)
    .mockResolvedValueOnce({ kind: "levels", levels: [] });
  await session.load();
  expect(await session.load()).toBe(false);
  expect(session.unavailable).toBe(true);
  expect(session.busy).toBe(false);
  expect(session.levels).toEqual([site]);
  expect(await session.load()).toBe(true);
  expect(session.levels).toEqual([]);
  session.dispose();
});
