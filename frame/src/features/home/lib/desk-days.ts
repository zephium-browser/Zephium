import type { HomeModel } from "$domain/home";
import type { AgentRequest } from "$domain/desk-agents";
import type { DeskDay, DeskEntry } from "./layout";

const pad = (value: number) => String(value).padStart(2, "0");

/** A local date key and the minutes after its midnight, as Home keys its searches. */
export function localDay(at: number): { key: string; minutes: number } {
  const date = new Date(at);
  return {
    key: `${date.getFullYear()}-${pad(date.getMonth() + 1)}-${pad(date.getDate())}`,
    minutes: date.getHours() * 60 + date.getMinutes(),
  };
}

/** A request to the agent keys its lane apart from any search's. */
export const agentLane = (request: string) => `agent:${request}`;

/**
 * The desk's days with the agent's requests set among the searches by when
 * they were asked, newest first; a request on a day with no searches makes
 * that day. A request at the same minute as a search stands above it.
 */
export function deskDays(model: HomeModel, requests: readonly AgentRequest[]): DeskDay[] {
  const days: DeskDay[] = [model.today, ...model.earlier];
  if (!requests.length) return days;
  const byDay = new Map<string, DeskEntry[]>(days.map((day) => [day.key, [...day.entries]]));
  for (const request of requests) {
    const { key, minutes } =
      request.at === null ? { key: model.today.key, minutes: -1 } : localDay(request.at);
    const entries = byDay.get(key) ?? [];
    byDay.set(key, entries);
    const at = entries.findIndex((entry) =>
      entry.kind === "agent" ? (entry.request.at ?? -1) <= (request.at ?? -1) : entry.at <= minutes,
    );
    entries.splice(at === -1 ? entries.length : at, 0, {
      kind: "agent",
      id: agentLane(request.id),
      at: minutes,
      request,
    });
  }
  const keys = [...byDay.keys()].sort((a, b) => (a < b ? 1 : a > b ? -1 : 0));
  // Today stays first even when it holds nothing yet.
  const ordered = [model.today.key, ...keys.filter((key) => key !== model.today.key)];
  return ordered.map((key) => ({ key, entries: byDay.get(key) ?? [] }));
}
