import { afterEach, expect, test, vi } from "vitest";
import type { TimeCall, TimeResponse } from "$shared/ipc/bindings";
import { localDay } from "../time-model";
import { TimeSession } from "../report.svelte";

const clock = vi.hoisted(() => ({
  tick: null as (() => void) | null,
  calls: [] as TimeCall[],
}));

vi.mock("$shared/lib/visible-interval", () => ({
  everyWhileVisible: (_ms: number, tick: () => void) => {
    clock.tick = tick;
    return () => {
      clock.tick = null;
    };
  },
}));

vi.mock("$shared/ipc/bindings", async () => {
  const { mockBindings } = await import("$shared/testing/bindings");
  return mockBindings({
    timeCall: async (_profile: string, call: TimeCall): Promise<TimeResponse> => {
      clock.calls.push(call);
      if (call.kind === "focus_days") return { kind: "focus_days", days: [] };
      return {
        kind: "report",
        buckets: Array.from({ length: call.buckets }, () => ({ browse: 0, work: 0 })),
        previous: { browse: 0, work: 0 },
        sites: [],
      };
    },
  });
});

async function flush() {
  for (let turn = 0; turn < 20; turn += 1) await Promise.resolve();
}

afterEach(() => {
  clock.calls.length = 0;
  clock.tick = null;
  vi.useRealTimers();
});

test("a day that is today follows the clock past midnight", async () => {
  vi.useFakeTimers();
  vi.setSystemTime(new Date(2026, 9, 26, 23, 59));
  const session = new TimeSession("profile", "day");
  session.start();
  await flush();
  expect(session.period.start).toBe(localDay(new Date(2026, 9, 26)));

  vi.setSystemTime(new Date(2026, 9, 27, 0, 1));
  clock.tick?.();
  expect(session.report).toBeNull();
  expect(session.overview).toBeNull();
  expect(session.focus).toEqual([]);
  await flush();
  expect(session.period.start).toBe(localDay(new Date(2026, 9, 27)));
  const reports = clock.calls.filter((call) => call.kind === "report");
  expect(reports.at(-1)).toMatchObject({ from_hour: localDay(new Date(2026, 9, 27)) * 24 });
  session.stop();
});

test("a day the reader chose stays where it was put", async () => {
  vi.useFakeTimers();
  vi.setSystemTime(new Date(2026, 9, 26, 23, 59));
  const session = new TimeSession("profile", "day");
  session.start();
  await flush();
  const chosen = localDay(new Date(2026, 9, 26)) - 2;
  session.view({ span: "day", start: chosen });
  await flush();

  vi.setSystemTime(new Date(2026, 9, 27, 0, 1));
  clock.tick?.();
  await flush();
  expect(session.period.start).toBe(chosen);
  session.stop();
});
