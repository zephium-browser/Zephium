import type { DeskTask } from "$domain/desk-tasks";
import type { HomeModel, Search } from "$domain/home";
import type { WorkEnvironmentSnapshot } from "$shared/ipc/bindings";
import * as m from "$shared/i18n/messages";
import { calendarDay, taskStateLabel } from "$session/desk-chrome";

export const todaySections = [
  { id: "needs_you", glyph: "needs_you", label: taskStateLabel.needs_you },
  { id: "running", glyph: "running", label: taskStateLabel.running },
  { id: "finished", glyph: "done", label: m.desk_finished },
  { id: "waiting", glyph: "waiting", label: taskStateLabel.waiting },
  { id: "todo", glyph: "todo", label: taskStateLabel.todo },
  { id: "done", glyph: "done", label: m.desk_done_today },
] as const;

export type TodaySearch = { id: string; search: Search; day: string };

export function todayTasks(rows: readonly DeskTask[], now: Date) {
  const sections = {
    needs_you: [],
    running: [],
    finished: [],
    waiting: [],
    todo: [],
    done: [],
  } as Record<(typeof todaySections)[number]["id"], DeskTask[]>;
  const day = calendarDay(now);
  for (const row of rows) {
    if (
      row.state === "done" &&
      (!row.completedAt || calendarDay(new Date(row.completedAt)) !== day)
    )
      continue;
    const finished = row.finished && (row.state === "todo" || row.state === "waiting");
    sections[finished ? "finished" : row.state].push(row);
  }
  return sections;
}

export function looseSearches(home: HomeModel, snapshot: WorkEnvironmentSnapshot | null) {
  const placed = new Map<string, { id: string; area: string | null }>();
  for (const element of snapshot?.elements ?? []) {
    if (element.reference.kind === "search") placed.set(element.reference.search, element);
  }
  const searches: TodaySearch[] = [];
  for (const day of [home.today, ...home.earlier]) {
    for (const search of day.entries) {
      if (search.kind === "address" || placed.get(search.id)?.area) continue;
      searches.push({ id: placed.get(search.id)?.id ?? search.id, search, day: day.key });
      if (searches.length === 6) return searches;
    }
  }
  return searches;
}

const relative = new Intl.RelativeTimeFormat(undefined, { numeric: "auto", style: "short" });
const time = new Intl.DateTimeFormat(undefined, { hour: "numeric", minute: "2-digit" });
const date = new Intl.DateTimeFormat(undefined, { month: "short", day: "numeric" });

export function activityTime(at: number, now: Date) {
  if (!Number.isFinite(at) || at <= 0 || Number.isNaN(new Date(at).getTime())) return null;
  const minutes = Math.max(0, Math.floor((now.getTime() - at) / 60_000));
  if (minutes < 60) return relative.format(-minutes, "minute");
  if (minutes < 1440) return relative.format(-Math.floor(minutes / 60), "hour");
  return relative.format(-Math.floor(minutes / 1440), "day");
}

export function searchTime(search: TodaySearch, now: Date) {
  const at = new Date(`${search.day}T00:00:00`);
  if (
    !Number.isFinite(+at) ||
    !Number.isInteger(search.search.at) ||
    search.search.at < 0 ||
    search.search.at >= 1440
  )
    return null;
  if (calendarDay(now) !== +at) return date.format(at);
  at.setMinutes(search.search.at);
  return time.format(at);
}

const LOCAL_PICTURE =
  /^(?:zephium-(?:media|preview):\/\/localhost|http:\/\/zephium-(?:media|preview)\.localhost(?::\d+)?)\/[^\s]+$/u;

export function taskPicture(url: string | null) {
  return url && url.length <= 512 && LOCAL_PICTURE.test(url) ? url : null;
}

export function gridDestination(
  stops: readonly Pick<DOMRect, "left" | "top" | "width">[],
  index: number,
  key: string,
): number | null {
  const here = stops[index];
  if (!here) return null;
  switch (key) {
    case "ArrowLeft":
    case "ArrowRight": {
      const sign = key === "ArrowLeft" ? -1 : 1;
      let next = -1;
      let distance = Infinity;
      for (const [index, stop] of stops.entries()) {
        const dx = (stop.left - here.left) * sign;
        if (stop.top !== here.top || dx <= 0 || dx >= distance) continue;
        distance = dx;
        next = index;
      }
      return next;
    }
    case "ArrowUp":
    case "ArrowDown": {
      const sign = key === "ArrowUp" ? -1 : 1;
      let next = -1;
      let distance = Infinity;
      let horizontal = Infinity;
      const x = here.left + here.width / 2;
      for (const [index, stop] of stops.entries()) {
        const dy = (stop.top - here.top) * sign;
        if (dy <= 0) continue;
        const dx = Math.abs(stop.left + stop.width / 2 - x);
        if (dy > distance || (dy === distance && dx >= horizontal)) continue;
        distance = dy;
        horizontal = dx;
        next = index;
      }
      return next;
    }
    default:
      return null;
  }
}
