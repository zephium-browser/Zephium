import type { DeskTask, DeskTaskAsk } from "$domain/desk-tasks";
import * as m from "$shared/i18n/messages";

export const taskStateLabel = {
  needs_you: m.desk_state_needs,
  running: m.desk_state_running,
  waiting: m.desk_state_waiting,
  todo: m.desk_state_todo,
  done: m.desk_state_done,
};

const weekday = new Intl.DateTimeFormat(undefined, { weekday: "short" });
const calendar = new Intl.DateTimeFormat(undefined, { day: "numeric", month: "short" });

export function calendarDay(date: Date) {
  return new Date(date.getFullYear(), date.getMonth(), date.getDate()).getTime();
}

export function taskDue(due: DeskTask["due"], now: Date) {
  if (!due || !/^\d{4}-\d{2}-\d{2}$/u.test(due.date)) return null;
  const at = new Date(`${due.date}T00:00:00`);
  const [year, month, day] = due.date.split("-").map(Number);
  if (at.getFullYear() !== year || at.getMonth() + 1 !== month || at.getDate() !== day) return null;
  const today = calendarDay(now);
  const week = new Date(now.getFullYear(), now.getMonth(), now.getDate() + 7).getTime();
  return {
    text:
      +at === today
        ? m.task_due_today()
        : (+at > today && +at < week ? weekday : calendar).format(at),
    late: +at < today,
  };
}

export function askText(ask: DeskTaskAsk | null) {
  return ask?.kind === "session" ? ask.ask.text : (ask?.text ?? null);
}

export function askKey(task: DeskTask) {
  const ask = task.ask;
  if (ask?.kind === "session") return JSON.stringify([task.area, ask.session, ask.ask.id]);
  if (ask?.kind === "work") return JSON.stringify([task.area, ask.objective, ask.step]);
  return JSON.stringify([task.area, ask?.kind, ask?.objective, task.activity]);
}
