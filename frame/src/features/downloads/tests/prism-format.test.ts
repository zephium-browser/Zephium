import { describe, expect, test } from "vitest";
import type { PrismJobView } from "$shared/ipc/bindings";
import {
  combinedProgress,
  filterCounts,
  formatDuration,
  jobLine,
  jobProgress,
  matchesFilter,
  matchesSearch,
  segmentSlices,
} from "../lib/prism-format";

const job = (patch: Partial<PrismJobView> = {}): PrismJobView => ({
  id: "01J0000000000000000000000A",
  kind: "file",
  url: "https://example.com/setup.exe",
  file_name: "setup.exe",
  dir: "C:\\Downloads",
  status: "downloading",
  bytes_done: 50,
  total_bytes: 200,
  speed_bps: 1024,
  eta_secs: 75,
  active_connections: 4,
  segments: [],
  storage_profile: "01J000000000000000000000SP",
  media_site: null,
  thumbnail_url: null,
  page_title: null,
  format_preset: null,
  error: null,
  created_at: 1,
  ...patch,
});

describe("filters", () => {
  test("sort jobs into the five tabs", () => {
    const jobs = [
      job(),
      job({ id: "b", status: "paused" }),
      job({ id: "c", status: "failed", error: "network" }),
      job({ id: "d", status: "completed", kind: "media", media_site: "youtube" }),
      job({ id: "e", status: "merging", kind: "media" }),
    ];
    expect(filterCounts(jobs)).toEqual({ all: 5, active: 2, media: 2, completed: 1, stopped: 2 });
    expect(matchesFilter(jobs[3]!, "completed")).toBe(true);
    expect(matchesFilter(jobs[1]!, "active")).toBe(false);
  });

  test("search the name, title and address, ignoring case", () => {
    const media = job({ page_title: "Cat Video Compilation", file_name: "cats.mp4" });
    expect(matchesSearch(media, "  compilation ")).toBe(true);
    expect(matchesSearch(media, "EXAMPLE.COM")).toBe(true);
    expect(matchesSearch(media, "dogs")).toBe(false);
    expect(matchesSearch(media, "")).toBe(true);
  });
});

describe("progress", () => {
  test("is unknown without a size and full once done", () => {
    expect(jobProgress(job())).toBe(0.25);
    expect(jobProgress(job({ total_bytes: null }))).toBeUndefined();
    expect(jobProgress(job({ status: "completed", total_bytes: null }))).toBe(1);
    expect(jobProgress(job({ bytes_done: 999 }))).toBe(1);
  });

  test("combines only running jobs with a size", () => {
    const jobs = [
      job({ bytes_done: 100, total_bytes: 100 }),
      job({ id: "b", bytes_done: 0, total_bytes: 300 }),
      job({ id: "c", status: "paused", bytes_done: 0, total_bytes: 10_000 }),
      job({ id: "d", total_bytes: null }),
    ];
    expect(combinedProgress(jobs)).toBe(0.25);
    expect(combinedProgress([job({ status: "completed" })])).toBeUndefined();
  });

  test("maps connection ranges onto the file", () => {
    const slices = segmentSlices(
      [
        { start: 0, end: 100, pos: 50, status: "active" },
        { start: 100, end: 200, pos: 200, status: "done" },
        { start: null, end: null, pos: null, status: "idle" },
        { start: 300, end: 250, pos: 0, status: "idle" },
      ],
      200,
    );
    expect(slices).toEqual([
      { left: 0, width: 0.5, filled: 0.5, status: "active" },
      { left: 0.5, width: 0.5, filled: 1, status: "done" },
    ]);
    expect(segmentSlices([{ start: 0, end: 1, pos: 0, status: "active" }], null)).toEqual([]);
  });
});

describe("labels", () => {
  test("format durations", () => {
    expect(formatDuration(75)).toBe("1:15");
    expect(formatDuration(3725)).toBe("1:02:05");
    expect(formatDuration(null)).toBeNull();
    expect(formatDuration(Number.NaN)).toBeNull();
  });

  test("describe a running, finished and failed job", () => {
    const running = jobLine(job());
    expect(running).toContain("Downloading");
    expect(running).toContain("4 connections");
    expect(running).toContain("left");
    expect(jobLine(job({ status: "completed" }))).toMatch(/^Done/);
    expect(jobLine(job({ status: "failed", error: "disk_full" }))).toBe("Disk is full");
  });
});
