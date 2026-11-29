import type {
  ActivityEntry_Serialize as ActivityEntry,
  TaskSection_Serialize as TaskSection,
} from "$shared/ipc/bindings";

const sameKey = (left: TaskSection["key"], right: TaskSection["key"]) =>
  JSON.stringify(left) === JSON.stringify(right);

/** A later page continues the section the earlier one ended in. */
export function joinSections(
  earlier: readonly TaskSection[],
  later: readonly TaskSection[],
): TaskSection[] {
  const joined = [...earlier];
  for (const section of later) {
    const last = joined.at(-1);
    if (last && sameKey(last.key, section.key)) {
      const seen = new Set(last.rows.map((row) => row.id));
      joined[joined.length - 1] = {
        ...last,
        total: section.total,
        rows: [...last.rows, ...section.rows.filter((row) => !seen.has(row.id))],
      };
    } else joined.push(section);
  }
  return joined;
}

/** Two newest-first runs of entries as one, each entry once. Entries carry no id; one is the
 *  same entry when every field is. */
export function joinEntries(newer: readonly ActivityEntry[], older: readonly ActivityEntry[]) {
  const seen = new Set<string>();
  return [...newer, ...older].filter((entry) => {
    const key = JSON.stringify(entry);
    if (seen.has(key)) return false;
    seen.add(key);
    return true;
  });
}
