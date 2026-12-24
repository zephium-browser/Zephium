import { describe, expect, it } from "vitest";
import {
  formatIndicatorMeta,
  indicatorPercent,
  middleTruncateFilename,
  pruneCancellingIds,
  withCancellingId,
  withoutCancellingId,
  type IndicatorMetaInput,
  type IndicatorMetaLabels,
} from "../lib/indicator-format";

const labels: IndicatorMetaLabels = {
  starting: "Starting…",
  waiting: "Waiting…",
  held: "Waiting for your decision",
  paused: "Paused",
};

function meta(overrides: Partial<IndicatorMetaInput> = {}): string {
  return formatIndicatorMeta({
    state: "downloading",
    percent: 42,
    receivedBytes: 4_456_448,
    receivedText: "4.2 MB",
    speedBps: 3_800_000,
    speedText: "3.8 MB/s",
    showPercentage: true,
    showSpeed: true,
    labels,
    ...overrides,
  });
}

describe("indicator filename truncation", () => {
  it("keeps the extension whole and shortens the stem in the middle", () => {
    const name = middleTruncateFilename("Zephium-Windows-x64-setup (1).exe", 24);
    expect(name).toContain("…");
    expect(name.endsWith(".exe")).toBe(true);
    expect(name.length).toBeLessThanOrEqual(24);
    expect(name.startsWith("Zephium")).toBe(true);
    expect(name).not.toMatch(/\.e…$/u);
  });
  it("leaves short names untouched", () => {
    expect(middleTruncateFilename("report.pdf", 24)).toBe("report.pdf");
    expect(middleTruncateFilename("a.exe", 24)).toBe("a.exe");
  });
  it("truncates names without an extension and dotfiles without inventing one", () => {
    const plain = middleTruncateFilename("a-very-long-download-without-extension", 18);
    expect(plain).toContain("…");
    expect(plain.length).toBeLessThanOrEqual(18);
    const dotfile = middleTruncateFilename(".very-long-hidden-configuration-file", 18);
    expect(dotfile.startsWith(".")).toBe(true);
    expect(dotfile.length).toBeLessThanOrEqual(18);
  });
  it("never splits surrogate pairs or combining code points into halves", () => {
    const name = middleTruncateFilename("下载-😀-".repeat(8) + ".mp4", 20);
    expect(name.endsWith(".mp4")).toBe(true);
    expect(Array.from(name).length).toBeLessThanOrEqual(20);
    expect(name).not.toMatch(
      /[\uD800-\uDBFF](?![\uDC00-\uDFFF])|(?<![\uD800-\uDBFF])[\uDC00-\uDFFF]/u,
    );
  });
});

describe("indicator metadata line", () => {
  it("shows percent and speed when both are enabled", () => {
    expect(meta()).toBe("42% • 3.8 MB/s");
  });
  it("honours the percentage and speed toggles without dangling separators", () => {
    expect(meta({ showPercentage: false })).toBe("3.8 MB/s");
    expect(meta({ showSpeed: false })).toBe("42%");
    expect(meta({ showPercentage: false, showSpeed: false })).toBe("4.2 MB");
  });
  it("falls back to bytes received when the total is unknown and never prints NaN%", () => {
    expect(meta({ percent: null, receivedText: "12.4 MB" })).toBe("12.4 MB • 3.8 MB/s");
    expect(meta({ percent: Number.NaN })).toBe("4.2 MB • 3.8 MB/s");
    expect(indicatorPercent(Number.NaN)).toBeNull();
    expect(indicatorPercent(null)).toBeNull();
    expect(indicatorPercent(140)).toBe(100);
    expect(indicatorPercent(-2)).toBe(0);
  });
  it("shows Starting… before the first byte and Waiting… only while held for an answer", () => {
    expect(
      meta({
        state: "starting",
        percent: 0,
        receivedBytes: 0,
        receivedText: "0 B",
        speedBps: 0,
        speedText: "0 B/s",
      }),
    ).toBe("Starting…");
    expect(
      meta({ percent: 0, receivedBytes: 0, receivedText: "0 B", speedBps: 0, speedText: "0 B/s" }),
    ).toBe("Starting…");
    expect(meta({ state: "waiting" })).toBe("Waiting…");
    expect(meta({ state: "held", percent: 100 })).toBe("Waiting for your decision");
    expect(meta({ state: "paused", percent: 50, receivedText: "2.1 MB" })).toBe("Paused • 2.1 MB");
  });
  it("omits zero speed while bytes still arrive", () => {
    expect(meta({ percent: 12, speedBps: 0, speedText: "0 B/s" })).toBe("12%");
    expect(meta({ percent: 12, speedBps: 0, speedText: "0 B/s", showPercentage: false })).toBe(
      "4.2 MB",
    );
  });
});

describe("indicator cancel-in-flight markers", () => {
  it("keeps a marker while its entry is active and drops it once settled", () => {
    const cancelling = new Set(["a", "b"]);
    const active = [
      { id: "a", state: "downloading" },
      { id: "b", state: "starting" },
    ];
    expect(pruneCancellingIds(cancelling, active)).toBe(cancelling);
    const settled = [
      { id: "a", state: "cancelled" },
      { id: "b", state: "downloading" },
    ];
    expect([...pruneCancellingIds(cancelling, settled)]).toEqual(["b"]);
    expect(pruneCancellingIds(new Set(["a"]), [{ id: "a", state: "failed" }]).size).toBe(0);
    expect(pruneCancellingIds(new Set(["a"]), []).size).toBe(0);
    expect(pruneCancellingIds(new Set(), []).size).toBe(0);
  });
  it("ignores recent settled rows and keeps rapid repeated cancels single", () => {
    const entries = [
      { id: "a", state: "cancelled" },
      { id: "b", state: "waiting" },
      { id: "c", state: "held" },
    ];
    expect([...pruneCancellingIds(new Set(["a", "b", "c"]), entries)]).toEqual(["b", "c"]);
    const empty = new Set<string>();
    const once = withCancellingId(empty, "a");
    expect([...once]).toEqual(["a"]);
    expect(withCancellingId(once, "a")).toBe(once);
    expect([...withoutCancellingId(once, "a")]).toEqual([]);
    expect(withoutCancellingId(once, "missing")).toBe(once);
  });
});
