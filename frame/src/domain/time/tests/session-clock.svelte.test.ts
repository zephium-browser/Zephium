import { afterEach, expect, test, vi } from "vitest";
import type { TimeCall, TimeResponse } from "$shared/ipc/bindings";
import { liveBucket } from "../time-model";
import { TimeSession } from "../report.svelte";

const clock = vi.hoisted(() => ({
  tick: null as (() => void) | null,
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
  clock.tick = null;
  vi.useRealTimers();
});

test("the live bucket follows the hour while the surface stays open", async () => {
  vi.useFakeTimers();
  vi.setSystemTime(new Date(2026, 9, 26, 14, 59));
  const session = new TimeSession("profile", "day");
  session.start();
  await flush();
  expect(liveBucket(session.period, new Date(session.now))).toBe(14);

  // A refresh an hour later must move the bucket the chart marks as now;
  // before the clock was kept, this read still pointed at the opening hour.
  vi.setSystemTime(new Date(2026, 9, 26, 15, 1));
  clock.tick?.();
  await flush();
  expect(liveBucket(session.period, new Date(session.now))).toBe(15);
  session.stop();
});
