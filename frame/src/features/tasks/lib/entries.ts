import type {
  SectionKey_Serialize as SectionKey,
  TaskRow_Serialize as TaskRow,
  TaskSection_Serialize as TaskSection,
} from "$shared/ipc/bindings";
import { addDays } from "./calendar";

/** One line of a drawn list: a section's heading, a run of empty days, a task, or what a
 *  section holds beyond the rows Rust sent for it. */
export type Entry =
  | { kind: "heading"; key: string; section: SectionKey; total: number; folded: boolean | null }
  | { kind: "gap"; key: string; from: string; to: string }
  | { kind: "row"; key: string; row: TaskRow; section: SectionKey }
  | { kind: "more"; key: string; section: SectionKey; hidden: number };

/** A section's identity, stable across reads. */
export const sectionId = (key: SectionKey): string =>
  typeof key === "string" ? key : JSON.stringify(key);

/** The day a section stands for, when it is one. */
export const dayOf = (key: SectionKey): string | null =>
  typeof key === "object" && "day" in key && typeof key.day === "string" ? key.day : null;

/** Finished work folds away under its heading until it is asked for. */
const foldable = (key: SectionKey): boolean =>
  key === "done" ||
  (typeof key === "object" &&
    "state" in key &&
    (key.state === "done" || key.state === "cancelled"));

export const priorities = ["none", "low", "medium", "high", "urgent"] as const;
export type Priority = (typeof priorities)[number];

export function shiftPriority(priority: Priority, delta: 1 | -1): Priority {
  const at = priorities.indexOf(priority) + delta;
  return priorities[Math.max(0, Math.min(priorities.length - 1, at))]!;
}

/**
 * Rust's sections as the list draws them. A foldable section is folded unless `unfolded`
 * names it; empty days between two dated sections become one quiet line; a section Rust
 * capped says how much more it holds. The last section is still paging when `paging`, so
 * its remainder arrives with the next page rather than as a "more" line.
 */
export function entriesOf(
  sections: readonly TaskSection[],
  options: { unfolded: ReadonlySet<string>; paging: boolean; fold: boolean },
): Entry[] {
  const entries: Entry[] = [];
  let previousDay: string | null = null;
  sections.forEach((section, index) => {
    const id = sectionId(section.key);
    const day = dayOf(section.key);
    if (day !== null && previousDay !== null) {
      const from = addDays(previousDay, 1);
      if (from < day) entries.push({ kind: "gap", key: `gap:${from}`, from, to: addDays(day, -1) });
    }
    previousDay = day ?? previousDay;
    const folded = options.fold && foldable(section.key) ? !options.unfolded.has(id) : null;
    entries.push({
      kind: "heading",
      key: `h:${id}`,
      section: section.key,
      total: section.total,
      folded,
    });
    if (folded) return;
    for (const row of section.rows)
      entries.push({ kind: "row", key: row.id, row, section: section.key });
    const last = index === sections.length - 1;
    const hidden = section.total - section.rows.length;
    if (hidden > 0 && !(last && options.paging))
      entries.push({ kind: "more", key: `m:${id}`, section: section.key, hidden });
  });
  return entries;
}

/** The rows in drawn order, which is the order the keyboard walks. */
export const rowIds = (entries: readonly Entry[]): string[] =>
  entries.flatMap((entry) => (entry.kind === "row" ? [entry.row.id] : []));

/** A row's neighbours inside its own section, for moving it one place up or down. */
export function neighbours(sections: readonly TaskSection[], id: string, delta: 1 | -1) {
  for (const section of sections) {
    const at = section.rows.findIndex((row) => row.id === id);
    if (at < 0) continue;
    const to = at + delta;
    if (to < 0 || to >= section.rows.length) return null;
    const without = section.rows.filter((row) => row.id !== id);
    const moved = section.rows[at]!;
    const ordered = [...without.slice(0, to), moved, ...without.slice(to)];
    return ordered.map((row) => ({ id: row.id, sortKey: row.sort_key }));
  }
  return null;
}

/**
 * Rows native has just finished stay where they were for a moment, ticked, before they
 * leave: a row the new read still has shows its finished state, one it no longer has is
 * put back after the nearest line that stayed. Only confirmed completions are held.
 */
export function holdFinishing(
  next: readonly Entry[],
  before: readonly Entry[],
  finishing: ReadonlyMap<string, TaskRow>,
): Entry[] {
  if (!finishing.size) return next as Entry[];
  const out = next.map((entry) =>
    entry.kind === "row" && finishing.has(entry.row.id)
      ? { ...entry, row: finishing.get(entry.row.id)! }
      : entry,
  );
  for (const [id, row] of finishing) {
    if (out.some((entry) => entry.kind === "row" && entry.row.id === id)) continue;
    const at = before.findIndex((entry) => entry.kind === "row" && entry.row.id === id);
    if (at < 0) continue;
    const held = before[at] as Extract<Entry, { kind: "row" }>;
    let place = 0;
    for (let index = at - 1; index >= 0; index--) {
      const anchor = out.findIndex((entry) => entry.key === before[index]!.key);
      if (anchor >= 0) {
        place = anchor + 1;
        break;
      }
    }
    out.splice(place, 0, { ...held, row });
  }
  return out;
}
