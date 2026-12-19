import { formatLocale } from "./format-locale";

let formats:
  | {
      locale: string;
      time: Intl.DateTimeFormat;
      weekday: Intl.DateTimeFormat;
      date: Intl.DateTimeFormat;
      year: Intl.DateTimeFormat;
    }
  | undefined;

function labels() {
  const locale = formatLocale();
  if (formats?.locale === locale) return formats;
  formats = {
    locale,
    time: new Intl.DateTimeFormat(locale, { hour: "numeric", minute: "2-digit" }),
    weekday: new Intl.DateTimeFormat(locale, { weekday: "long" }),
    date: new Intl.DateTimeFormat(locale, { day: "numeric", month: "short" }),
    year: new Intl.DateTimeFormat(locale, { day: "numeric", month: "short", year: "numeric" }),
  };
  return formats;
}

/** Local midnight can be 23 or 25 hours from the next one. */
export function startOfDay(time: number, daysAgo = 0): number {
  const date = new Date(time);
  return new Date(date.getFullYear(), date.getMonth(), date.getDate() - daysAgo).getTime();
}

export function untilTomorrow(now: number): number {
  return startOfDay(now, -1) - now;
}

/** Recent rows show a time today, yesterday's label, a weekday or a date. */
export function recentDate(time: number, now: number, yesterday: () => string): string {
  const today = startOfDay(now);
  if (time >= today) return labels().time.format(time);
  if (time >= startOfDay(today, 1)) return yesterday();
  if (time >= startOfDay(today, 6)) return labels().weekday.format(time);
  return new Date(time).getFullYear() === new Date(now).getFullYear()
    ? labels().date.format(time)
    : labels().year.format(time);
}
