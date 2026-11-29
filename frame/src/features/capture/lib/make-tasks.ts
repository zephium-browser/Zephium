import type { MakeTasksSource, ResourceId, SpaceId } from "$shared/ipc/bindings";
import type { ResourceDraft, ResourceIntent } from "$shared/ipc/resource-wire";

/** Rust's own cap on "Make these tasks"; it cuts the list the same way. */
const MAX_ITEMS = 20;
const MAX_TITLE = 200;

export type Item = { title: string; on: boolean };
export type Home = { area: SpaceId | null; project: ResourceId | null };

/** The items an agent's result listed, trimmed and without repeats. */
export function itemsFrom(titles: readonly string[]): Item[] {
  const seen = new Set<string>();
  const items: Item[] = [];
  for (const raw of titles) {
    const title = raw.trim().slice(0, MAX_TITLE);
    const key = title.toLocaleLowerCase();
    if (!title || seen.has(key)) continue;
    seen.add(key);
    items.push({ title, on: true });
    if (items.length === MAX_ITEMS) break;
  }
  return items;
}

/** The chosen items as one atomic write; native relates them to the source. */
export function makeTasksIntent(
  items: readonly Item[],
  home: Home,
  owner: "you" | "agent",
  source: MakeTasksSource,
  related: readonly string[] = [],
): ResourceIntent | null {
  const drafts = items
    .filter((item) => item.on && item.title.trim())
    .map((item): ResourceDraft => ({
      title: item.title.trim().slice(0, MAX_TITLE),
      pinned: false,
      related: [...related],
      content: {
        kind: "task",
        details: {
          priority: "none",
          steps: [],
          completed_at: null,
          deadline: null,
          duration: null,
        },
        description: "",
        completed: false,
        status: home.area ? "ready" : "inbox",
        owner,
        origin: source.kind === "agent" ? { agent: { session: source.session } } : "you",
        area: home.area,
        project: home.area ? home.project : null,
        agent: null,
        next_action: null,
        repeat: null,
        reminders: [],
        due_date: null,
        due_time: null,
        context: null,
        sort_key: null,
        work: null,
      },
    }));
  return drafts.length ? { kind: "create_tasks", drafts, source } : null;
}
