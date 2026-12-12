import { SvelteMap } from "svelte/reactivity";
import type { ToolKind } from "$shared/ipc/bindings";
export type ToolViewState = {
  query: string;
  filter: string;
  title: string;
  draft: string;
  composing: boolean;
  submitted: boolean;
  scrollTop: number;
};
export type ToolHostProps = {
  profile: string;
  tool: ToolKind;
  state: Readonly<ToolViewState>;
  edit: (patch: Partial<ToolViewState>) => void;
  profileName?: string;
  onclose: () => void;
};
const LIMIT = 24;
const sessions = new SvelteMap<string, ToolViewState>();
export function toolSession(profile: string, tool: ToolKind): ToolViewState {
  const key = `${profile}:${tool}`;
  const existing = sessions.get(key);
  if (existing) {
    // Reinserted on every read, so the bound evicts the least recently used
    // draft rather than the oldest one, which may belong to the open view.
    sessions.delete(key);
    sessions.set(key, existing);
    return existing;
  }
  const state = $state<ToolViewState>({
    query: "",
    // Tasks opens on what is due now; a list that opens on everything is a
    // list you have to narrow before you can read it.
    filter: tool === "time" || tool === "tasks" ? "today" : "all",
    title: "",
    draft: "",
    composing: false,
    submitted: false,
    scrollTop: 0,
  });
  if (sessions.size >= LIMIT) {
    const oldest = sessions.keys().next().value;
    if (oldest) sessions.delete(oldest);
  }
  sessions.set(key, state);
  return state;
}
/** At most `limit` UTF-16 units of `text`, never splitting a surrogate pair:
 *  its two units are one character. */
function bounded(text: string, limit: number): string {
  if (text.length <= limit) return text;
  const cut = text.slice(0, limit);
  const last = cut.charCodeAt(cut.length - 1);
  return last >= 0xd800 && last <= 0xdbff ? cut.slice(0, -1) : cut;
}
export function editTool(state: ToolViewState, patch: Partial<ToolViewState>) {
  if (patch.query !== undefined) state.query = bounded(patch.query, 1024);
  if (patch.title !== undefined) state.title = bounded(patch.title, 256);
  if (patch.draft !== undefined) state.draft = bounded(patch.draft, 16384);
  if (patch.filter !== undefined) state.filter = bounded(patch.filter, 32);
  if (patch.composing !== undefined) state.composing = patch.composing;
  if (patch.submitted !== undefined) state.submitted = patch.submitted;
  if (patch.scrollTop !== undefined)
    state.scrollTop = Number.isFinite(patch.scrollTop) ? Math.max(0, patch.scrollTop) : 0;
}
