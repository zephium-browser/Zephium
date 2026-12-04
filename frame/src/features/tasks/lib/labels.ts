import * as m from "$shared/i18n/messages";
import type {
  AgentPhase,
  ProjectState,
  ResourceError,
  SectionKey_Serialize as SectionKey,
  TaskPriority,
  TaskState_Serialize as TaskState,
} from "$shared/ipc/bindings";
import { monthLabel, shortDay, timeLabel } from "./calendar";

/** Words every task surface draws, built once. Getters and functions, so each read
 *  follows the active locale. */
export const DAY_WORDS = {
  get today() {
    return m.task_due_today();
  },
  get tomorrow() {
    return m.task_due_tomorrow();
  },
  get yesterday() {
    return m.task_due_yesterday();
  },
};

export const PRIORITY_LABEL: Record<TaskPriority, () => string> = {
  urgent: m.task_priority_urgent,
  high: m.task_priority_high,
  medium: m.task_priority_medium,
  low: m.task_priority_low,
  none: m.task_priority_none,
};

export const STATE_LABEL: Record<TaskState, () => string> = {
  inbox: m.tasks_place_inbox,
  ready: m.tasks_state_ready,
  running: m.tasks_state_running,
  waiting: m.task_state_waiting,
  needs_you: m.task_state_needs_you,
  done: m.tasks_state_done,
  cancelled: m.task_state_cancelled,
};

/** The states a person may set. Running and Needs you are the system's alone. */
export const PERSON_STATES: readonly TaskState[] = ["ready", "waiting", "done", "cancelled"];
export const settable = (state: TaskState) => PERSON_STATES.includes(state);

export const PHASE_LABEL: Record<AgentPhase, () => string> = {
  planning: m.tasks_phase_planning,
  running: m.tasks_state_running,
  waiting: m.task_state_waiting,
  needs_you: m.task_state_needs_you,
  finished: m.tasks_phase_finished,
};

export const PROJECT_STATE_LABEL: Record<ProjectState, () => string> = {
  planned: m.tasks_project_planned,
  active: m.tasks_project_active,
  paused: m.tasks_project_paused,
  done: m.tasks_project_done,
};

/** Why a write did not land, in the words the surface shows. */
export function refusalText(error: ResourceError): string {
  switch (error) {
    case "conflict":
      return m.tasks_refused_conflict();
    case "capacity":
      return m.tasks_refused_capacity();
    case "set_by_zephium":
      return m.tasks_refused_set_by_zephium();
    case "needs_area":
      return m.tasks_refused_needs_area();
    case "needs_agent":
      return m.tasks_refused_needs_agent();
    case "agents_off":
      return m.tasks_refused_agents_off();
    case "not_your_task":
      return m.tasks_refused_not_yours();
    case "not_found":
      return m.tasks_task_gone();
    case "private":
      return m.tasks_private();
    case "tasks_off":
      return m.tasks_off();
    case "invalid":
      return m.tasks_refused_invalid();
    case "outcome_unknown":
      return m.tasks_refused_unknown();
    case "unavailable":
      return m.tasks_refused_unavailable();
  }
}

/** A refusal worth sending the same write again for. */
export const retryable = (error: ResourceError) =>
  error === "unavailable" || error === "outcome_unknown";

export type Names = { area: (id: string) => string | null; project: (id: string) => string | null };

/** A section's heading. */
export function sectionTitle(key: SectionKey, today: string, names: Names): string {
  if (key === "overdue") return m.task_section_overdue();
  if (key === "today") return m.task_section_today();
  if (key === "finished") return m.tasks_section_finished();
  if (key === "ready") return m.tasks_section_anytime();
  if (key === "loose") return m.tasks_section_loose();
  if (key === "done") return m.tasks_section_done();
  if ("day" in key && key.day) return shortDay(key.day, today, DAY_WORDS);
  if ("later" in key && key.later) return monthLabel(key.later.year, key.later.month - 1);
  if ("state" in key && key.state) return STATE_LABEL[key.state]();
  if ("phase" in key && key.phase) return PHASE_LABEL[key.phase]();
  if ("project" in key && key.project) return names.project(key.project) ?? m.tasks_section_loose();
  if ("area" in key && key.area) return names.area(key.area) ?? m.tasks_section_no_area();
  return m.tasks_section_loose();
}

/** A task's date as its chip says it, and how close it is. */
export function dueOf(
  date: string | null,
  today: string,
): { label: string; tone: "overdue" | "today" | "later" } | null {
  if (date === null) return null;
  return {
    label: shortDay(date, today, DAY_WORDS),
    tone: date < today ? "overdue" : date === today ? "today" : "later",
  };
}

/**
 * What a row's due chip says: the time alone on its own day or under that
 * day's heading, else the day and the time; nothing under the heading that
 * already names its day.
 */
export function dueText(
  due: { date: string | null; time: string | null; deadline: string | null },
  today: string,
  under: string | null = null,
): string | null {
  const day = due.date ?? due.deadline;
  if (day === null) return null;
  const own = due.date !== null && (due.date === today || due.date === under);
  if (due.time && due.date !== null)
    return own
      ? timeLabel(due.time)
      : `${shortDay(due.date, today, DAY_WORDS)} ${timeLabel(due.time)}`;
  return day === under ? null : shortDay(day, today, DAY_WORDS);
}
