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

const indentOf = (raw: string) => {
  let column = 0;
  for (const char of raw) {
    if (char === " ") column += 1;
    else if (char === "\t") column += 4 - (column % 4);
    else break;
  }
  return column;
};

/**
 * The list items a result's text holds, read as Rust reads them for "Make these
 * tasks": bullets and numbered lines outside code, checkboxes unticked.
 */
export function listItems(markdown: string): string[] {
  const items: string[] = [];
  let fence: { mark: string; length: number } | null = null;
  const columns: number[] = [];
  for (const raw of markdown.split("\n")) {
    const line = raw.trim();
    if (!line) continue;
    const column = indentOf(raw);
    if (!fence) {
      while (columns.length && columns.at(-1)! > column) columns.pop();
      if (column - (columns.at(-1) ?? 0) >= 4) continue;
    }
    const run = /^(`{3,}|~{3,})/u.exec(line)?.[1];
    if (run) {
      if (!fence) fence = { mark: run[0]!, length: run.length };
      else if (
        run[0] === fence.mark &&
        run.length >= fence.length &&
        !line.slice(run.length).trim()
      )
        fence = null;
      continue;
    }
    if (fence) continue;
    const marker = /^(?:[-*] |\d+\. )/u.exec(line)?.[0];
    if (!marker) continue;
    columns.push(column + marker.length);
    let text = line.slice(marker.length).trim();
    if (text.startsWith("[ ] ")) text = text.slice(4).trim();
    if (!text || text === "[ ]" || text.includes("\0")) continue;
    text = [...text].slice(0, MAX_TITLE).join("");
    if (!items.includes(text)) items.push(text);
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
