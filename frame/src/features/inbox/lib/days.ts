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
