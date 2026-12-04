import type {
  AutomationGrant,
  AutomationRefusal,
  AutomationStatus,
  AutomationSummary,
  TriggerV1,
} from "$shared/ipc/bindings";
import type { AutomationState } from "$domain/automations";
import { IS_MAC } from "$shared/platform";
import * as m from "$shared/i18n/messages";

/** A page change is read about every quarter hour while the computer is awake. */
const WATCH_MINUTES = 15;
const MINUTE = 60_000;
const DAY = 24 * 60 * MINUTE;

const clock = (hour: number, minute: number) =>
  new Intl.DateTimeFormat(undefined, { hour: "numeric", minute: "2-digit" }).format(
    new Date(2024, 0, 1, hour, minute),
  );
/** 1 is Monday, as native counts. 1 January 2024 was a Monday. */
export const weekday = (day: number, width: "long" | "short" | "narrow" = "long") =>
  new Intl.DateTimeFormat(undefined, { weekday: width }).format(new Date(2024, 0, day));
const list = (items: string[]) =>
  new Intl.ListFormat(undefined, { style: "long", type: "conjunction" }).format(items);

function siteOf(url: string): string {
  try {
    return new URL(url).hostname.replace(/^www\./u, "");
  } catch {
    return url;
  }
}

const same = (a: readonly number[], b: readonly number[]) =>
  a.length === b.length && b.every((day) => a.includes(day));

/** The trigger in one plain sentence: "Every Monday at 9:00". */
export function triggerWords(trigger: TriggerV1): string {
  switch (trigger.kind) {
    case "schedule": {
      const time = clock(trigger.hour, trigger.minute);
      const days = trigger.weekdays;
      if (!days.length || days.length === 7) return m.automation_when_daily({ time });
      if (same(days, [1, 2, 3, 4, 5])) return m.automation_when_weekdays({ time });
      if (same(days, [6, 7])) return m.automation_when_weekends({ time });
      if (days.length === 1) return m.automation_when_weekly({ day: weekday(days[0]!), time });
      const sorted = [...days].sort((a, b) => a - b).map((day) => weekday(day, "short"));
      return m.automation_when_days({ days: list(sorted), time });
    }
    case "page_change":
      return trigger.url.trim()
        ? m.automation_when_page({ site: siteOf(trigger.url) })
        : m.automation_when_any_page();
    case "new_results":
      return m.automation_when_results({ query: trigger.query });
    case "task_due":
      return m.automation_when_task();
    case "mail":
      return m.automation_when_mail();
    case "calendar":
      return m.automation_when_calendar();
    case "github":
      return m.automation_when_github();
    case "site_open":
      return m.automation_when_site();
  }
}

/** The next time a schedule fires after `now`, in the person's own time; null for other triggers. */
export function nextRun(trigger: TriggerV1, now = new Date()): Date | null {
  if (trigger.kind !== "schedule") return null;
  for (let ahead = 0; ahead < 8; ahead++) {
    const at = new Date(now.getFullYear(), now.getMonth(), now.getDate() + ahead);
    const day = at.getDay() === 0 ? 7 : at.getDay();
    if (trigger.weekdays.length && !trigger.weekdays.includes(day)) continue;
    at.setHours(trigger.hour, trigger.minute, 0, 0);
    if (at > now) return at;
  }
  return null;
}

const dayStart = (at: Date) => new Date(at.getFullYear(), at.getMonth(), at.getDate()).getTime();

/** A moment in short words: "9:00", "Tomorrow 9:00", "Mon 9:00", "24 Nov, 9:00". */
export function moment(at: Date, now = new Date()): string {
  const time = clock(at.getHours(), at.getMinutes());
  const days = Math.round((dayStart(at) - dayStart(now)) / DAY);
  if (days === 0) return m.automation_today_at({ time });
  if (days === 1) return m.automation_tomorrow_at({ time });
  if (days === -1) return m.automation_yesterday_at({ time });
  if (days > 1 && days < 7)
    return m.automation_day_at({ day: weekday(at.getDay() || 7, "short"), time });
  const date = new Intl.DateTimeFormat(undefined, {
    day: "numeric",
    month: "short",
    ...(at.getFullYear() === now.getFullYear() ? {} : { year: "numeric" }),
  }).format(at);
  return m.automation_day_at({ day: date, time });
}

/** When it runs next, for its row and its header. */
/** `native` is when Rust's scheduler runs it next (ms), once a list has said; it wins over the clock here. */
export function nextWords(
  trigger: TriggerV1,
  state: AutomationState,
  now = new Date(),
  native?: number | null,
): string {
  if (state === "paused") return m.automation_state_paused();
  if (state === "running") return m.automation_state_running();
  if (state === "waiting") return m.automation_state_waiting();
  if (trigger.kind === "page_change") return m.automation_checks({ minutes: WATCH_MINUTES });
  const next =
    native === undefined ? nextRun(trigger, now) : native === null ? null : new Date(native);
  return next ? m.automation_next({ when: moment(next, now) }) : m.automation_state_on();
}

export function refusalWords(refusal: AutomationRefusal): string {
  switch (refusal) {
    case "invalid":
      return m.automation_refused_invalid();
    case "private":
      return m.automation_refused_private();
    case "not_found":
      return m.automation_refused_not_found();
    case "conflict":
      return m.automation_refused_conflict();
    case "capacity":
      return m.automation_refused_capacity();
    case "unavailable":
      return m.automation_refused_unavailable();
    case "outcome_unknown":
      return m.automation_refused_unknown();
    case "disabled":
      return m.automation_refused_disabled();
    case "cloud_unavailable":
      return m.automation_cloud_pro();
    case "trigger_unavailable":
      return m.automation_refused_trigger();
    case "grant_required":
      return m.automation_refused_grant();
    case "approval_required":
      return m.automation_refused_approval();
    case "executor_unavailable":
      return m.automation_refused_executor();
    case "model_refused":
      return m.automation_refused_model();
    case "time_limit":
      return m.automation_refused_time_limit();
    case "denied":
      return m.automation_refused_denied();
    case "read_refused":
      return m.automation_refused_read();
    case "robots_denied":
      return m.automation_refused_robots();
    case "selector_missing":
      return m.automation_refused_selector();
    case "interrupted":
      return m.automation_refused_interrupted();
  }
}

/** Why native would not draft from these words, said as a next step. */
export function draftRefusalWords(refusal: AutomationRefusal): string {
  switch (refusal) {
    case "invalid":
      return m.automations_draft_invalid();
    case "trigger_unavailable":
      return m.automations_draft_trigger();
    case "model_refused":
      return m.automations_draft_model();
    case "time_limit":
      return m.automations_draft_time_limit();
    case "executor_unavailable":
      return m.automations_draft_executor();
    default:
      return refusalWords(refusal);
  }
}

export function statusWords(status: AutomationStatus): string {
  switch (status) {
    case "queued":
      return m.automation_run_queued();
    case "running":
      return m.automation_state_running();
    case "waiting_on_you":
      return m.automation_state_waiting();
    case "cancelled":
      return m.automation_run_cancelled();
    case "done":
      return m.automation_run_done();
    case "failed":
      return m.automation_run_failed();
    case "skipped":
      return m.automation_run_skipped();
  }
}

/** What a run found, in one line. */
export function summaryWords(summary: AutomationSummary): string {
  switch (summary.kind) {
    case "pending":
      return m.automation_summary_pending();
    case "baseline_established":
      return m.automation_summary_baseline();
    case "no_change":
      return m.automation_summary_none();
    case "output":
      return summary.excerpt.replace(/\s+/gu, " ").trim() || m.automation_summary_changed();
    case "refused":
      return refusalWords(summary.reason);
  }
}

/** What it may do, in plain sentences: what it reads and how, and that it asks before sending. */
export function reachWords(trigger: TriggerV1, grants: readonly AutomationGrant[]): string[] {
  const signedIn = grants.map((grant) =>
    m.automation_can_signed_in({ site: siteOf(grant.origin) }),
  );
  const page =
    trigger.kind === "page_change" &&
    !grants.some((grant) => siteOf(grant.origin) === siteOf(trigger.url))
      ? [m.automation_can_read({ site: siteOf(trigger.url) })]
      : [];
  const reads = page.length || signedIn.length ? [] : [m.automation_can_public()];
  return [...page, ...reads, ...signedIn, m.automation_can_ask()];
}

export const placeWords = () => (IS_MAC ? m.automation_runs_mac() : m.automation_runs_pc());
