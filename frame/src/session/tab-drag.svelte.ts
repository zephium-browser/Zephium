import { commands } from "$shared/ipc/bindings";
import { settle } from "$domain/operations";
import { tabs } from "$domain/tabs";
let id = $state<string | null>(null);
let over = $state(false);
let failed = $state(false);
let pending = false;
let gesture = 0;
let taskDrop: ((tab: string, area: string) => void) | null = null;

export function onTaskDrop(handler: NonNullable<typeof taskDrop>) {
  taskDrop = handler;
  return () => {
    if (taskDrop === handler) taskDrop = null;
  };
}

export function dropOnTask(target: Element | null, tab: string) {
  const area = target?.closest<HTMLElement>("[data-task-row]")?.dataset.taskRow;
  if (!area) return false;
  if (keepable(tab)) taskDrop?.(tab, area);
  return true;
}
export const draggedId = () => id;
export const overEssentials = () => over;
export const moveFailed = () => failed;
export function begin(value: string) {
  gesture++;
  id = value;
  failed = false;
}
/** Only a web page can be kept: a tab with nothing open yet, or one the
 *  browser itself owns, has no site to keep. */
export function keepable(value: string) {
  const tab = tabs.listedTabs().find((candidate) => candidate.id === value);
  return !!tab?.url && (tab.content ?? "web") === "web";
}
export function hover(x: number, y: number) {
  over =
    id !== null &&
    keepable(id) &&
    !!document.elementFromPoint(x, y)?.closest("[data-essentials-drop]");
}
export function end() {
  const active = id !== null;
  const generation = ++gesture;
  id = null;
  over = false;
  if (active)
    void commands.tabDragOver(null, null).catch(() => {
      if (generation === gesture) failed = true;
    });
}
/** Takes a tab out of the split it is in, then places it as `move` would. */
export async function leaveSplit(
  value: string,
  place: { essential: boolean; before: string | null } | null,
) {
  if (pending) return;
  pending = true;
  failed = false;
  try {
    const result = await settle(commands.tabsLeaveSplit(value), 5000);
    if (result.outcome === "failed" || result.outcome === "rejected") throw new Error("settlement");
  } catch {
    failed = true;
    return;
  } finally {
    pending = false;
  }
  if (place) await move(value, place.essential, place.before);
}

export async function move(value: string, essential: boolean, before: string | null = null) {
  if (pending) return;
  pending = true;
  failed = false;
  try {
    const result = await settle(commands.tabsSetEssential(value, essential, before), 5000);
    if (result.outcome === "failed" || result.outcome === "rejected") throw new Error("settlement");
  } catch {
    failed = true;
  } finally {
    pending = false;
  }
}
