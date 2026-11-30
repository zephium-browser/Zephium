const pad = (value: number) => String(value).padStart(2, "0");
const iso = (date: Date) =>
  `${date.getFullYear()}-${pad(date.getMonth() + 1)}-${pad(date.getDate())}`;

/** A quick date in the person's own calendar day: today, tomorrow, or next Monday. */
export function dayFrom(which: "today" | "tomorrow" | "week", now: Date): string {
  const day = new Date(now.getFullYear(), now.getMonth(), now.getDate());
  if (which === "tomorrow") day.setDate(day.getDate() + 1);
  if (which === "week") day.setDate(day.getDate() + ((8 - day.getDay()) % 7 || 7));
  return iso(day);
}

const DAY = 86_400_000;
const at = (day: string) => {
  const parts = /^(\d{4})-(\d{2})-(\d{2})$/u.exec(day);
  return parts ? new Date(Number(parts[1]), Number(parts[2]) - 1, Number(parts[3])) : null;
};

/** A day as short as it can be said: a word near today, a weekday within the week, else the date. */
export function dayWords(
  day: string,
  today: string,
  words: { today: string; tomorrow: string; yesterday: string },
): string {
  const date = at(day);
  const from = at(today);
  if (!date || !from) return day;
  const distance = Math.round((date.getTime() - from.getTime()) / DAY);
  if (distance === 0) return words.today;
  if (distance === 1) return words.tomorrow;
  if (distance === -1) return words.yesterday;
  if (distance > 1 && distance < 7)
    return new Intl.DateTimeFormat(undefined, { weekday: "long" }).format(date);
  return new Intl.DateTimeFormat(undefined, {
    month: "short",
    day: "numeric",
    ...(date.getFullYear() === from.getFullYear() ? {} : { year: "numeric" }),
  }).format(date);
}

/** "09:30" in the person's clock. */
export function clockWords(time: string): string {
  const parts = /^(\d{2}):(\d{2})$/u.exec(time);
  if (!parts) return time;
  return new Intl.DateTimeFormat(undefined, { hour: "numeric", minute: "2-digit" }).format(
    new Date(2026, 0, 1, Number(parts[1]), Number(parts[2])),
  );
}
