import { expect, test, vi } from "vitest";
import type { WorkHumanCheckResponseV1 } from "$shared/ipc/bindings";
import { WorkHumanSession } from "../human.svelte";
const native = vi.hoisted(() => ({ check: vi.fn(), read: vi.fn(), continueCmd: vi.fn() }));
vi.mock("$shared/ipc/bindings", async () => {
  const { mockBindings } = await import("$shared/testing/bindings");
  return mockBindings({
    workHumanCheck: native.check,
    workHumanPages: native.read,
    workHumanContinue: native.continueCmd,
  });
});
vi.mock("$shared/ipc/native-events", () => ({
  events: { workHumanChanged: { listen: async () => () => {} } },
}));
const page = { attempt: "attempt", step: "step", generation: 2 };
const response: WorkHumanCheckResponseV1 = {
  version: 1,
  profile: "profile",
  work: "work",
  page,
  outcome: "waiting",
};
async function session() {
  native.read.mockResolvedValue({
    version: 1,
    profile: "profile",
    work: "work",
    accepted: false,
    pages: [],
    error: null,
  });
  const session = new WorkHumanSession("profile");
  session.update(["work"]);
  await session.start();
  return session;
}
test("concurrent checks coalesce and wait for exact native identity", async () => {
  const current = await session();
  let settle: (response: WorkHumanCheckResponseV1) => void = () => {};
  native.check.mockImplementation(
    () =>
      new Promise((done) => {
        settle = done;
      }),
  );
  const first = current.check("work", page);
  expect(current.check("work", page)).toBe(first);
  await vi.waitFor(() => expect(native.check).toHaveBeenCalledWith("profile", "work", page));
  settle({ ...response, page: { ...page, generation: 1 } });
  expect(await first).toBe("unavailable");
  native.check.mockResolvedValue(response);
  expect(await current.check("work", page)).toBe("waiting");
  current.dispose();
});
test("disposed scope and transport refusal cannot produce a negative wall result", async () => {
  const current = await session();
  native.check.mockRejectedValueOnce(new Error("fixture transport"));
  expect(await current.check("work", page)).toBe("unavailable");
  let settle: (response: WorkHumanCheckResponseV1) => void = () => {};
  native.check.mockImplementation(
    () =>
      new Promise((done) => {
        settle = done;
      }),
  );
  const pending = current.check("work", page);
  await Promise.resolve();
  current.dispose();
  settle(response);
  expect(await pending).toBe("unavailable");
});

const heldPage = {
  id: { attempt: "attempt", step: "step", generation: 2 },
  phase: "waiting_for_human" as const,
  reason: "sign_in" as const,
  remaining_millis: 60_000,
  document_revision: "1",
  can_continue: true,
  can_extend: false,
  work_memory: false,
};

test("an older page read cannot put back a page an action already settled", async () => {
  const current = new WorkHumanSession("profile");
  current.update(["work"]);
  let settleRead!: (value: unknown) => void;
  const reads = native.read.mock.calls.length;
  native.read.mockReturnValueOnce(new Promise((resolve) => (settleRead = resolve)));
  const starting = current.start();
  await vi.waitFor(() => expect(native.read).toHaveBeenCalledTimes(reads + 1));
  native.continueCmd.mockResolvedValueOnce({
    version: 1,
    profile: "profile",
    work: "work",
    accepted: true,
    pages: [],
    error: null,
  });
  await current.continue("work", page, "anonymous");
  expect(current.pages.get("work")).toEqual([]);
  settleRead({
    version: 1,
    profile: "profile",
    work: "work",
    accepted: true,
    pages: [heldPage],
    error: null,
  });
  await starting;
  await new Promise((resolve) => setTimeout(resolve));
  expect(current.pages.get("work")).toEqual([]);
  current.dispose();
});

test("a failed page read is asked again while the work stays", async () => {
  vi.useFakeTimers();
  try {
    native.read.mockReset();
    native.read.mockRejectedValueOnce(new Error("fixture transport"));
    native.read.mockResolvedValue({
      version: 1,
      profile: "profile",
      work: "work",
      accepted: false,
      pages: [
        {
          id: { attempt: "attempt", step: "step", generation: 2 },
          phase: "waiting_for_human",
          reason: "sign_in",
          remaining_millis: 60_000,
          document_revision: "1",
          can_continue: true,
          can_extend: false,
          work_memory: false,
        },
      ],
      error: null,
    });
    const current = new WorkHumanSession("profile");
    current.update(["work"]);
    await current.start();
    await vi.advanceTimersByTimeAsync(0);
    expect(native.read).toHaveBeenCalledTimes(1);
    expect(current.pages.get("work")).toBeUndefined();
    await vi.advanceTimersByTimeAsync(1000);
    expect(native.read).toHaveBeenCalledTimes(2);
    expect(current.pages.get("work")).toHaveLength(1);
    // A list that arrives stops the asking once nothing is held.
    native.read.mockResolvedValue({
      version: 1,
      profile: "profile",
      work: "work",
      accepted: false,
      pages: [],
      error: null,
    });
    await vi.advanceTimersByTimeAsync(1000);
    expect(current.pages.get("work")).toEqual([]);
    const settled = native.read.mock.calls.length;
    await vi.advanceTimersByTimeAsync(4000);
    expect(native.read).toHaveBeenCalledTimes(settled);
    current.dispose();
  } finally {
    vi.useRealTimers();
  }
});

test("a persistent read failure stops polling after three retries", async () => {
  vi.useFakeTimers();
  const current = new WorkHumanSession("profile");
  try {
    native.read.mockReset().mockRejectedValue(new Error("offline"));
    current.update(["work"]);
    await current.start();
    await vi.advanceTimersByTimeAsync(10000);
    expect(native.read).toHaveBeenCalledTimes(4);
  } finally {
    current.dispose();
    vi.useRealTimers();
  }
});
