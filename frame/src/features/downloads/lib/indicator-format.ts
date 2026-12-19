/** Pure formatting helpers for the floating download indicator. */

export type IndicatorMetaState = "starting" | "waiting" | "downloading" | "paused" | "held";

const ACTIVE_ENTRY_STATES = new Set(["starting", "waiting", "downloading", "paused", "held"]);

export const NO_CANCELLING_IDS: ReadonlySet<string> = new Set();

export function withCancellingId(cancelling: ReadonlySet<string>, id: string): ReadonlySet<string> {
  if (cancelling.has(id)) return cancelling;
  const next = new Set(cancelling);
  next.add(id);
  return next;
}

export function withoutCancellingId(
  cancelling: ReadonlySet<string>,
  id: string,
): ReadonlySet<string> {
  if (!cancelling.has(id)) return cancelling;
  const next = new Set(cancelling);
  next.delete(id);
  return next;
}

/** Keeps cancel-in-flight markers only for entries that are still active. */
export function pruneCancellingIds(
  cancelling: ReadonlySet<string>,
  entries: readonly { id: string; state: string }[],
): ReadonlySet<string> {
  if (cancelling.size === 0) return cancelling;
  const active = new Set<string>();
  for (const entry of entries) {
    if (ACTIVE_ENTRY_STATES.has(entry.state)) active.add(entry.id);
  }
  const next = new Set<string>();
  for (const id of cancelling) if (active.has(id)) next.add(id);
  return next.size === cancelling.size ? cancelling : next;
}

export type IndicatorMetaLabels = {
  starting: string;
  waiting: string;
  held: string;
  paused: string;
};

export type IndicatorMetaInput = {
  state: IndicatorMetaState;
  percent: number | null;
  receivedBytes: number;
  receivedText: string;
  speedBps: number;
  speedText: string;
  showPercentage: boolean;
  showSpeed: boolean;
  labels: IndicatorMetaLabels;
};

/** Sanitised whole percent, or null when the total is unknown or malformed. */
export function indicatorPercent(percent: number | null | undefined): number | null {
  if (typeof percent !== "number" || !Number.isFinite(percent)) return null;
  return Math.max(0, Math.min(100, Math.round(percent)));
}

/**
 * The line under a download's name. Every part is real: a missing percentage
 * falls back to bytes received, a zero speed is omitted, and nothing is ever
 * joined around an empty part or printed as `NaN%`.
 */
export function formatIndicatorMeta(input: IndicatorMetaInput): string {
  const { state, labels } = input;
  if (state === "waiting") return labels.waiting;
  if (state === "held") return labels.held;
  if (state === "paused") {
    return [labels.paused, input.receivedText].filter(Boolean).join(" • ");
  }
  if (state === "starting") return labels.starting;

  const received = input.receivedText || "0 B";
  const speed =
    input.showSpeed && Number.isFinite(input.speedBps) && input.speedBps > 0 ? input.speedText : "";
  // Before the first byte arrives there is nothing to count or rate yet.
  if (input.receivedBytes <= 0 && input.speedBps <= 0) return labels.starting;
  const parts: string[] = [];
  if (input.showPercentage) {
    const percent = indicatorPercent(input.percent);
    parts.push(percent === null ? received : `${percent}%`);
  }
  if (speed) parts.push(speed);
  if (parts.length === 0) parts.push(received);
  return parts.join(" • ");
}

/**
 * Shortens a filename in the middle while keeping its extension whole, so
 * `Zephium-Windows-x64-setup (1).exe` stays recognisable as an `.exe` and is
 * never cut to `…setup (1).e…`.
 */
export function middleTruncateFilename(name: string, maxChars = 30): string {
  const chars = Array.from(name);
  const limit = Math.max(8, Math.floor(maxChars));
  if (chars.length <= limit) return name;
  const ellipsis = "…";

  const dot = chars.lastIndexOf(".");
  const extensionChars =
    dot > 0 && chars.length - dot > 1 && chars.length - dot <= 12 ? chars.length - dot : 0;
  const extension = extensionChars > 0 ? chars.slice(dot).join("") : "";
  const stem = extensionChars > 0 ? chars.slice(0, dot) : chars;
  const budget = limit - ellipsis.length - extensionChars;

  if (budget < 4) {
    return `${chars.slice(0, limit - ellipsis.length).join("")}${ellipsis}`;
  }
  const headCount = Math.ceil(budget * 0.58);
  const tailCount = budget - headCount;
  const head = stem.slice(0, headCount).join("").trimEnd();
  const tail = stem
    .slice(stem.length - tailCount)
    .join("")
    .trimStart();
  return `${head}${ellipsis}${tail}${extension}`;
}
