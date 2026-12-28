import type { TaskRow } from "$domain/resources";

/** The task a focus round is for, as the person picked it in Tasks. */
export type FocusTask = { id: string; title: string };

/** Picked tasks are kept per profile in this document's own storage: a task
 *  never crosses profiles, and nothing leaves the machine. */
const PREFIX = "zephium.focus.task";

/** The stored form is JSON, so a title may hold any character a task may. */
const MAX_TASK_ID = 256;
export const MAX_TASK_TITLE = 512;

type Store = Pick<Storage, "getItem" | "setItem" | "removeItem">;

export function focusTaskKey(profile: string): string {
  return `${PREFIX}.${profile}`;
}

/** A stored task, or null for nothing picked and for anything malformed: a
 *  hand-edited value may only lose the subject of a round, never break it. */
export function parseFocusTask(raw: string | null): FocusTask | null {
  if (raw === null || raw === "") return null;
  try {
    const value: unknown = JSON.parse(raw);
    if (typeof value !== "object" || value === null) return null;
    const { id, title } = value as Record<string, unknown>;
    if (typeof id !== "string" || id.length === 0 || id.length > MAX_TASK_ID) return null;
    if (typeof title !== "string" || title.length === 0) return null;
    return { id, title: title.slice(0, MAX_TASK_TITLE) };
  } catch {
    return null;
  }
}

export function serializeFocusTask(task: FocusTask): string {
  return JSON.stringify({ id: task.id, title: task.title.slice(0, MAX_TASK_TITLE) });
}

function storage(): Store | null {
  try {
    return globalThis.localStorage ?? null;
  } catch {
    return null;
  }
}

export function readFocusTask(profile: string, store: Store | null = storage()): FocusTask | null {
  try {
    return parseFocusTask(store?.getItem(focusTaskKey(profile)) ?? null);
  } catch {
    return null;
  }
}

export function writeFocusTask(
  profile: string,
  task: FocusTask | null,
  store: Store | null = storage(),
): void {
  if (store === null) return;
  try {
    if (task === null) store.removeItem(focusTaskKey(profile));
    else store.setItem(focusTaskKey(profile), serializeFocusTask(task));
  } catch {
    // A full or denied store leaves the round without a subject, not broken.
  }
}

/** The tasks a picker offers: open ones with an id a write can name, in the
 *  order Tasks listed them. */
export function offeredTasks(rows: readonly TaskRow[]): TaskRow[] {
  return rows.filter((row) => row.status !== "done" && !row.pending);
}
