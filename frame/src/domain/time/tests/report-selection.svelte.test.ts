import { afterEach, expect, test, vi } from "vitest";
import type { TimeCall, TimeResponse } from "$shared/ipc/bindings";
import { TimeSession } from "../report.svelte";

const native = vi.hoisted(() => ({
  fail: false,
  failSite: false,
  failFocus: false,
  calls: [] as TimeCall[],
}));

vi.mock("$shared/ipc/bindings", async () => {
  const { mockBindings } = await import("$shared/testing/bindings");
  return mockBindings({
    timeCall: async (_profile: string, call: TimeCall): Promise<TimeResponse> => {
      native.calls.push(call);
      if (native.fail || (native.failSite && call.kind !== "focus_days" && call.site))
        return { kind: "error", error: "unavailable" };
      if (native.failFocus && call.kind === "focus_days")
        return { kind: "error", error: "unavailable" };
      if (call.kind === "focus_days")
        return {
          kind: "focus_days",
          days: [{ day: call.from_day, seconds: 600, sessions: 1, completed: 1 }],
        };
      return {
        kind: "report",
        buckets: Array.from({ length: call.buckets }, () => ({ browse: 60, work: 0 })),
        previous: { browse: 60, work: 0 },
        sites: [],
      };
    },
  });
});

async function flush() {
  for (let turn = 0; turn < 20; turn += 1) await Promise.resolve();
}

afterEach(() => {
  native.fail = false;
  native.failSite = false;
  native.failFocus = false;
  native.calls.length = 0;
});

test("a changed period drops the last period's figures before its read", async () => {
  const session = new TimeSession("profile", "day");
  await session.refresh();
  expect(session.overview).not.toBeNull();
  expect(session.report).not.toBeNull();
  expect(session.focus).toEqual([
    { day: session.period.start, seconds: 600, sessions: 1, completed: 1 },
  ]);

  native.fail = true;
  session.shift(-1);
  expect(session.overview).toBeNull();
  expect(session.report).toBeNull();
  expect(session.focus).toEqual([]);
  await flush();
  expect(session.overview).toBeNull();
  expect(session.failed).toBe(true);
});

test("a failed refresh of the same period keeps its figures", async () => {
  const session = new TimeSession("profile", "day");
  await session.refresh();
  const overview = session.overview;
  native.fail = true;
  await session.refresh();
  expect(session.overview).toBe(overview);
  expect(session.failed).toBe(true);
});

test("a failed focus read keeps the days already shown", async () => {
  const session = new TimeSession("profile", "day");
  await session.refresh();
  const focus = session.focus;
  expect(focus).toHaveLength(1);

  native.failFocus = true;
  await session.refresh();
  expect(session.focus).toEqual(focus);
  expect(session.failed).toBe(false);
});

test("choosing a site drops only the report it replaces", async () => {
  const session = new TimeSession("profile", "day");
  await session.refresh();
  const overview = session.overview;
  native.fail = true;
  session.select("x.com");
  expect(session.report).toBeNull();
  expect(session.overview).toBe(overview);
  await flush();
  expect(session.report).toBeNull();
});

test("a failed site refresh preserves the last report and signals failure", async () => {
  const session = new TimeSession("profile", "day");
  session.select("x.com");
  await flush();
  const report = session.report;
  expect(report).not.toBeNull();
  native.failSite = true;
  await session.refresh();
  expect(session.failed).toBe(true);
  expect(session.report).toBe(report);
});
