import * as m from "$shared/i18n/messages";
import type { Reminder, Repeat, RepeatUnit } from "$shared/ipc/bindings";

const WEEKDAYS = 0b0011111;

/** The repeats a menu offers; anything else Rust holds reads as custom. */
export const REPEATS = ["daily", "weekdays", "weekly", "monthly", "yearly"] as const;
export type RepeatPreset = (typeof REPEATS)[number];

const plain = (unit: RepeatUnit, weekdays = 0): Repeat => ({
  every: 1,
  unit,
  weekdays,
  month_day: null,
  from: "due",
  until: null,
});

export function repeatOf(preset: RepeatPreset): Repeat {
  switch (preset) {
    case "daily":
      return plain("day");
    case "weekdays":
      return plain("week", WEEKDAYS);
    case "weekly":
      return plain("week");
    case "monthly":
      return plain("month");
    case "yearly":
      return plain("year");
  }
}

export function presetOf(repeat: Repeat | null): RepeatPreset | "custom" | null {
  if (repeat === null) return null;
  if (
    repeat.every !== 1 ||
    repeat.from !== "due" ||
    repeat.until !== null ||
    repeat.month_day !== null
  )
    return "custom";
  if (repeat.unit === "week" && repeat.weekdays === WEEKDAYS) return "weekdays";
  if (repeat.weekdays !== 0) return "custom";
  return ({ day: "daily", week: "weekly", month: "monthly", year: "yearly" } as const)[repeat.unit];
}

export const REPEAT_LABEL: Record<RepeatPreset | "custom", () => string> = {
  daily: m.tasks_repeat_daily,
  weekdays: m.tasks_repeat_weekdays,
  weekly: m.tasks_repeat_weekly,
  monthly: m.tasks_repeat_monthly,
  yearly: m.tasks_repeat_yearly,
  custom: m.tasks_repeat_custom,
};

/** Minutes before the due time a reminder menu offers. */
export const REMINDERS = [0, 15, 60, 1440] as const;

export function reminderLabel(minutes: number): string {
  if (minutes === 0) return m.tasks_reminder_at_time();
  if (minutes === 60) return m.tasks_reminder_hour();
  if (minutes === 1440) return m.tasks_reminder_day();
  return m.tasks_reminder_minutes({ count: minutes });
}

/** The one reminder before the due time a task has, if that is all it has. */
export function reminderOf(reminders: readonly Reminder[]): number | null {
  const first = reminders[0];
  return reminders.length === 1 && first?.kind === "before_due" ? first.minutes : null;
}
