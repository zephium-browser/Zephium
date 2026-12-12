import { expect, test, vi } from "vitest";
import { render } from "svelte/server";
import type { TimeResponse } from "$shared/ipc/bindings";

type Report = Extract<TimeResponse, { kind: "report" }>;

const held = vi.hoisted(() => ({ report: null as Report | null }));

vi.mock("$shared/ipc/bindings", async () => {
  const { mockBindings } = await import("$shared/testing/bindings");
  return mockBindings({
    settingGet: async () => null,
    timeCall: async () => ({ kind: "error", error: "unavailable" }),
    focusControl: async () => ({ accepted: true, operation_id: null }),
  });
});

vi.mock("$domain/time", async (importOriginal) => {
  const real = await importOriginal<typeof import("$domain/time")>();
  // Holds one week and whatever report the test puts in it, so the figures can
  // be read before and after a report has arrived without a live native side.
  class Holds {
    readonly profile: string;
    now = Date.now();
    period = { span: "week" as const, start: 0 };
    site: string | null = null;
    overview = null;
    focus = [];
    loading = false;
    failed = false;
    get report() {
      return held.report;
    }
    get current() {
      return true;
    }
    constructor(profile: string) {
      this.profile = profile;
    }
    start() {}
    stop() {}
    show() {}
  }
  return { ...real, TimeSession: Holds };
});

vi.mock("$domain/tabs", () => ({
  tabs: { profile: () => ({ id: "profile", name: "Alex", kind: "default" }) },
}));

import TimePanel from "../components/TimePanel.svelte";
import TimePage from "../components/TimePage.svelte";

const week = (buckets: { browse: number; work: number }[]): Report => ({
  kind: "report",
  buckets,
  previous: { browse: 0, work: 0 },
  sites: [],
});

test("a week with no report yet claims no daily average", () => {
  held.report = null;
  const panel = render(TimePanel, {
    props: { profile: "profile", span: "week", onopen: () => {} },
  });
  expect(panel.body).not.toContain("a day on average");
  const page = render(TimePage);
  expect(page.body).not.toContain("a day on average");
});

test("a week with a report keeps the daily average", () => {
  held.report = week([{ browse: 7200, work: 0 }]);
  const panel = render(TimePanel, {
    props: { profile: "profile", span: "week", onopen: () => {} },
  });
  expect(panel.body).toContain("a day on average");
  const page = render(TimePage);
  expect(page.body).toContain("a day on average");
});
