import { SvelteSet } from "svelte/reactivity";

export type StageFocus =
  { kind: "task"; area: string } | { kind: "search"; element: string } | null;
type FoldListener = (area: string) => void;

let focus = $state.raw<StageFocus>(null);
const listeners = new SvelteSet<FoldListener>();

function change(next: StageFocus) {
  const previous = focus;
  focus = next;
  if (previous?.kind !== "task") return;
  for (const listener of listeners) listener(previous.area);
}

export const stage = {
  get focus(): StageFocus {
    return focus;
  },
  focusTask(area: string): void {
    if (area.trim() && !(focus?.kind === "task" && focus.area === area))
      change({ kind: "task", area });
  },
  focusSearch(element: string): void {
    if (element.trim() && !(focus?.kind === "search" && focus.element === element))
      change({ kind: "search", element });
  },
  showToday(): void {
    change(null);
  },
  onfold(listener: FoldListener): () => void {
    listeners.add(listener);
    return () => listeners.delete(listener);
  },
};
