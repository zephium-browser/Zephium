import type { InstalledAgentV1 } from "$shared/ipc/bindings";
import { SvelteSet } from "svelte/reactivity";
import type { WorkEnvironmentSession } from "./environment.svelte";

export type StageFocus =
  { kind: "task"; area: string } | { kind: "search"; element: string } | null;
type FoldListener = (area: string) => void;

let session = $state.raw<WorkEnvironmentSession | null>(null);
let local = $state.raw<StageFocus>(null);
const listeners = new SvelteSet<FoldListener>();
let pendingStart: InstalledAgentV1 | null = null;
let agentStart: ((agent: InstalledAgentV1) => void) | null = null;
function readFocus(): StageFocus {
  if (!session) return local;
  const snapshot = session.snapshot;
  const saved = (session.viewDraft?.view ?? snapshot?.view)?.focus;
  if (saved?.kind === "area" && snapshot?.areas.some((a) => a.id === saved.area))
    return { kind: "task", area: saved.area };
  if (
    saved?.kind === "element" &&
    snapshot?.elements.some(
      (e) => e.id === saved.element && e.area === null && e.reference.kind === "search",
    )
  )
    return { kind: "search", element: saved.element };
  return null;
}

class StageProjection {
  focus = $derived.by(readFocus);
}
const projection = new StageProjection();
export function bindStage(next: WorkEnvironmentSession | null) {
  session = next;
  local = null;
}

function change(next: StageFocus) {
  const previous = projection.focus;
  if (next?.kind === "task" && previous?.kind === "task" && next.area === previous.area) return;
  if (next?.kind === "search" && previous?.kind === "search" && next.element === previous.element)
    return;
  if (!next && !previous) return;
  if (session) {
    const snapshot = session.snapshot;
    if (!snapshot) return;
    if (next?.kind === "task" && !snapshot.areas.some((a) => a.id === next.area)) return;
    session.checkpointFocus(
      next?.kind === "task"
        ? { kind: "area", area: next.area }
        : next
          ? { kind: "element", element: next.element }
          : null,
    );
  } else local = next;
  if (previous?.kind === "task") for (const listener of listeners) listener(previous.area);
}

export const stage = {
  get focus(): StageFocus {
    return projection.focus;
  },
  focusTask(area: string): void {
    if (area.trim()) change({ kind: "task", area });
  },
  focusSearch(element: string): void {
    if (!element.trim()) return;
    if (session) {
      const found = session.snapshot?.elements.find(
        (e) =>
          e.area === null &&
          e.reference.kind === "search" &&
          (e.id === element || e.reference.search === element),
      );
      if (!found) return;
      element = found.id;
    }
    change({ kind: "search", element });
  },
  showToday(): void {
    change(null);
  },
  requestAgentStart(agent: InstalledAgentV1): void {
    if (agentStart) agentStart(agent);
    else pendingStart = agent;
  },
  onagentstart(listener: (agent: InstalledAgentV1) => void): () => void {
    agentStart = listener;
    if (pendingStart) {
      const agent = pendingStart;
      pendingStart = null;
      listener(agent);
    }
    return () => {
      if (agentStart === listener) agentStart = null;
    };
  },
  onfold(listener: FoldListener): () => void {
    listeners.add(listener);
    return () => listeners.delete(listener);
  },
};
