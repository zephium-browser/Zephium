import * as m from "$shared/i18n/messages";

/**
 * The new tab greeting. Kept framework-free and deterministic in its input so
 * it can be translated from one catalog and asserted without a clock stub.
 */
export function greetingFor(at: Date): string {
  const hour = at.getHours();
  if (!Number.isInteger(hour)) return m.greeting_morning();
  if (hour < 5) return m.greeting_night();
  if (hour < 12) return m.greeting_morning();
  if (hour < 18) return m.greeting_afternoon();
  return m.greeting_evening();
}

/** A greeting only says something with a name to say it to: none without one. */
export function namedGreeting(at: Date, name: string | null | undefined): string | null {
  const first = (name ?? "").trim().split(/\s+/u)[0];
  return first ? m.ntp_greeting_named({ greeting: greetingFor(at), name: first }) : null;
}

/** The line under the time: the date, led by the greeting when there is one. */
export function dateLine(date: string, greeting: string | null): string {
  return greeting ? m.newtab_greeting_date({ greeting, date }) : date;
}
