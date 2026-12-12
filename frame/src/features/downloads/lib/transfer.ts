import type { DownloadView } from "$shared/ipc/bindings";
import { downloadProgress, formatDownloadBytes } from "$domain/downloads";
import * as m from "$shared/i18n/messages";
import { getLocale } from "$shared/i18n/runtime";

/** A smoothed rate per download, so time left settles instead of jumping
 *  with every progress report. */
export class TransferRate {
  #samples = new Map<string, { at: number; bytes: number; rate: number | null }>();

  /** Bytes a second, or null until there are two readings apart in time. */
  observe(id: string, bytes: number, now = performance.now()): number | null {
    const last = this.#samples.get(id);
    if (!last || bytes < last.bytes) {
      this.#samples.set(id, { at: now, bytes, rate: null });
      return null;
    }
    // A repeated reading carries no progress (the card re-renders for another
    // download too); it is not a measurement of zero speed.
    if (bytes === last.bytes) return last.rate;
    const elapsed = (now - last.at) / 1000;
    if (elapsed < 0.25) return last.rate;
    const instant = (bytes - last.bytes) / elapsed;
    const rate = last.rate === null ? instant : last.rate * 0.7 + instant * 0.3;
    this.#samples.set(id, { at: now, bytes, rate });
    return rate;
  }

  /** Pauses and interruptions end a sample window; their idle time is not transfer time. */
  retain(entries: Iterable<Pick<DownloadView, "id" | "state">>) {
    const keep = new Set(
      [...entries].filter((entry) => entry.state === "receiving").map((entry) => entry.id),
    );
    for (const id of this.#samples.keys()) if (!keep.has(id)) this.#samples.delete(id);
  }
}

type Durations = { second: Intl.NumberFormat; minute: Intl.NumberFormat; hour: Intl.NumberFormat };

const durations = new Map<string, Durations>();

/** Unit formats in the interface language, kept per language. */
function durationFormats(): Durations {
  const locale = getLocale();
  let formats = durations.get(locale);
  if (!formats) {
    const unitFormat = (unit: string, options: Intl.NumberFormatOptions = {}) =>
      new Intl.NumberFormat(locale, { style: "unit", unit, unitDisplay: "short", ...options });
    formats = {
      second: unitFormat("second"),
      minute: unitFormat("minute"),
      hour: unitFormat("hour", { maximumFractionDigits: 1 }),
    };
    durations.set(locale, formats);
  }
  return formats;
}

export function formatTimeLeft(seconds: number): string {
  const formats = durationFormats();
  // Round first, then pick the unit, so a time that reaches the next one reads
  // "1 min" or "1 hr" instead of "60 sec" or "60 min".
  const whole = Math.max(1, Math.ceil(seconds));
  if (whole < 60) return formats.second.format(whole);
  const minutes = Math.ceil(whole / 60);
  if (minutes < 60) return formats.minute.format(minutes);
  return formats.hour.format(whole / 3600);
}

/** The line under a download's name: how far along, and how long to go. */
export function transferLine(entry: DownloadView, rate: number | null): string {
  const received = formatDownloadBytes(entry.received);
  if (entry.state !== "receiving") return "";
  const progress = downloadProgress(entry);
  if (entry.total === null || progress === undefined) return received;
  const sizes = m.download_of({ received, total: formatDownloadBytes(entry.total) });
  if (progress === 1 || rate === null || rate <= 0) return sizes;
  const left = (Number(entry.total) - Number(entry.received)) / rate;
  return `${sizes} · ${m.download_time_left({ time: formatTimeLeft(left) })}`;
}
