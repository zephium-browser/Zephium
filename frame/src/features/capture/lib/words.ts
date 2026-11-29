import * as m from "$shared/i18n/messages";
import type { Repeat, ResourceError } from "$shared/ipc/bindings";
import type { ReadingWords } from "./tokens";

const MONDAY = Date.UTC(2024, 0, 1, 12);
const DAY_MS = 86_400_000;

function repeatWords(repeat: Repeat): string {
  let text: string;
  if (repeat.weekdays && repeat.unit === "week") {
    const names = new Intl.DateTimeFormat(undefined, { weekday: "short", timeZone: "UTC" });
    const days = [0, 1, 2, 3, 4, 5, 6]
      .filter((day) => repeat.weekdays & (1 << day))
      .map((day) => names.format(MONDAY + day * DAY_MS));
    text = m.capture_repeat_on({ days: new Intl.ListFormat(undefined).format(days) });
  } else {
    const one = repeat.every <= 1;
    const count = repeat.every;
    text = {
      day: one ? m.capture_repeat_day() : m.capture_repeat_days({ count }),
      week: one ? m.capture_repeat_week() : m.capture_repeat_weeks({ count }),
      month: one ? m.capture_repeat_month() : m.capture_repeat_months({ count }),
      year: one ? m.capture_repeat_year() : m.capture_repeat_years({ count }),
    }[repeat.unit];
  }
  return repeat.from === "completion" ? m.capture_repeat_after_done({ repeat: text }) : text;
}

const AGENTS: Record<string, string> = { codex: "Codex", claude: "Claude", gemini: "Gemini" };

/** The catalog's words for a reading, read on each use so they follow the locale. */
export const readingWords: ReadingWords = {
  get inbox() {
    return m.capture_inbox();
  },
  get today() {
    return m.task_due_today();
  },
  get tomorrow() {
    return m.task_due_tomorrow();
  },
  get priority() {
    return {
      urgent: m.task_priority_urgent(),
      high: m.task_priority_high(),
      medium: m.task_priority_medium(),
      low: m.task_priority_low(),
    };
  },
  get you() {
    return m.capture_make_you();
  },
  both: (agent) => m.capture_owner_both({ agent }),
  get chooseAgent() {
    return m.capture_choose_agent();
  },
  agent: (name) => AGENTS[name] ?? name.charAt(0).toLocaleUpperCase() + name.slice(1),
  repeat: repeatWords,
  date: (iso) =>
    new Intl.DateTimeFormat(undefined, {
      weekday: "short",
      day: "numeric",
      month: "short",
      timeZone: "UTC",
    }).format(new Date(`${iso}T12:00:00Z`)),
};

/** Why a capture did not land, in words that say what to do. */
export function failureWords(error: ResourceError): string {
  switch (error) {
    case "invalid":
      return m.capture_failed_invalid();
    case "capacity":
      return m.capture_failed_capacity();
    case "unavailable":
      return m.capture_failed_unavailable();
    case "tasks_off":
      return m.capture_failed_tasks_off();
    case "private":
      return m.capture_failed_private();
    case "agents_off":
      return m.capture_failed_agents_off();
    case "needs_agent":
      return m.capture_failed_needs_agent();
    case "outcome_unknown":
      return m.capture_failed_unknown();
    default:
      return m.capture_failed();
  }
}
