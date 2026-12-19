import * as m from "$shared/i18n/messages";
import { formatLocale } from "$shared/lib/format-locale";
import { recentDate, untilTomorrow } from "$shared/lib/recent-date";
import type { SectionKey } from "./sections";

export { untilTomorrow };

let formats: {
  locale: string;
  month: Intl.DateTimeFormat;
  monthYear: Intl.DateTimeFormat;
  relative: Intl.RelativeTimeFormat;
  plural: Intl.PluralRules;
} | null = null;

function f() {
  const locale = formatLocale();
  if (formats?.locale === locale) return formats;
  formats = {
    locale,
    month: new Intl.DateTimeFormat(locale, { month: "long" }),
    monthYear: new Intl.DateTimeFormat(locale, { month: "long", year: "numeric" }),
    relative: new Intl.RelativeTimeFormat(locale, { numeric: "auto" }),
    plural: new Intl.PluralRules(locale),
  };
  return formats;
}

export function rowDate(modified: number, now: number): string {
  return recentDate(modified, now, m.note_yesterday);
}

/** Milliseconds until `edited(modified, now)` reads differently. */
export function untilEditedChanges(modified: number, now: number): number {
  const age = now - modified;
  if (age < 45_000) return 45_000 - age;
  if (age < 45 * 60_000) {
    // Minutes are rounded, so "3 minutes" turns into "4" half a minute in.
    const next = (Math.floor((age - 30_000) / 60_000) + 1) * 60_000 + 30_000;
    return Math.min(next, 45 * 60_000) - age;
  }
  return untilTomorrow(now);
}

/** "Edited 3 minutes ago", for the open note. */
export function edited(modified: number, now: number): string {
  const seconds = Math.round((modified - now) / 1000);
  const when =
    Math.abs(seconds) < 45
      ? f().relative.format(0, "second")
      : Math.abs(seconds) < 45 * 60
        ? f().relative.format(Math.round(seconds / 60), "minute")
        : rowDate(modified, now);
  return m.note_edited({ when });
}

export function sectionLabel(key: SectionKey, now: number): string {
  switch (key.kind) {
    case "pinned":
      return m.note_section_pinned();
    case "today":
      return m.note_section_today();
    case "yesterday":
      return m.note_section_yesterday();
    case "week":
      return m.note_section_week();
    case "month":
      return m.note_section_month();
    case "results":
      return m.note_section_results();
    case "calendar": {
      const date = new Date(key.year, key.month, 1);
      return key.year === new Date(now).getFullYear()
        ? f().month.format(date)
        : f().monthYear.format(date);
    }
  }
}

export function noteCount(count: number): string {
  return f().plural.select(count) === "one"
    ? m.note_count_one({ count })
    : m.note_count_other({ count });
}
