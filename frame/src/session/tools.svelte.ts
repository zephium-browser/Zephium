import { surface as browser } from "$domain/surface";
import { events } from "$shared/ipc/native-events";

/** Everything about you that opens in the panel beside the left side. */
export type ToolKind =
  | "notes"
  | "tasks"
  | "automations"
  | "ai"
  | "time"
  | "history"
  | "downloads"
  | "bookmarks"
  | "account"
  | "inbox";

const SHORTCUT_TOOLS: readonly string[] = [
  "notes",
  "tasks",
  "ai",
  "time",
  "history",
  "downloads",
  "bookmarks",
  "inbox",
];

/** What each tool needs to read well; the panel never grows past the main view. */
const WIDTH: Record<ToolKind, number> = {
  history: 360,
  downloads: 360,
  bookmarks: 360,
  time: 360,
  account: 360,
  notes: 380,
  ai: 380,
  inbox: 400,
  tasks: 400,
  automations: 400,
};
export const panelWidth = (kind: ToolKind) => WIDTH[kind];
/** Tools that grow into a sheet over the main view. */
export const expandable = (kind: ToolKind) =>
  kind === "time" ||
  kind === "tasks" ||
  kind === "automations" ||
  kind === "inbox" ||
  kind === "history";

let tool = $state<ToolKind | null>(null);
let expanded = $state(false);
/** How much of the main view the open panel stands over, from its start edge. */
let cover = $state(0);
/** What had focus when the panel opened, so closing can give it back. */
let opener: HTMLElement | null = null;
let queued: { kind: ToolKind; opener: HTMLElement | null; expanded: boolean } | null = null;
let stop: (() => void) | null = null;
let generation = 0;
let initialized = false;
let initializing: Promise<void> | null = null;

export const activeTool = () => tool;
export const isExpanded = () => expanded;
/** The desk keeps its field and island beside the panel rather than under it. */
export const coverWidth = () => cover;
export function setCover(width: number) {
  cover = Math.max(0, Math.round(width));
}

function focusedChrome(): HTMLElement | null {
  if (typeof document === "undefined") return null;
  const active = document.activeElement;
  return document.hasFocus() && active instanceof HTMLElement && active !== document.body
    ? active
    : null;
}

/**
 * Opens a tool in the panel, or swaps the open one in place. The page is never
 * moved or resized for it: the panel floats over the main view.
 */
export function open(
  kind: ToolKind,
  options: { opener?: HTMLElement | null; expanded?: boolean } = {},
) {
  const from = options.opener !== undefined ? options.opener : focusedChrome();
  if (browser.currentPage() !== null) {
    queued = { kind, opener: from, expanded: options.expanded ?? false };
    void browser.open(null);
    return;
  }
  // The element that opened the first tool stays the one focus returns to.
  if (tool === null) opener = from;
  tool = kind;
  expanded = (options.expanded ?? false) && expandable(kind);
}

export function toggle(kind: ToolKind, options: { opener?: HTMLElement | null } = {}) {
  if (tool === kind && browser.currentPage() === null) close();
  else open(kind, options);
}

export function close() {
  queued = null;
  tool = null;
  expanded = false;
}

/** Hands the opener back once, for focus to return to. */
export function takeOpener() {
  const from = opener;
  opener = null;
  return from;
}

export function expand() {
  if (tool !== null && expandable(tool)) expanded = true;
}

export function fold() {
  expanded = false;
}

async function initialize(owner: number) {
  const unsubscribe = await events.uiCommand.listen(({ payload }) => {
    if (owner !== generation) return;
    if (payload.startsWith("tool.") && payload.endsWith(".expand")) {
      const kind = payload.slice(5, -7);
      if (SHORTCUT_TOOLS.includes(kind) && expandable(kind as ToolKind)) {
        open(kind as ToolKind, { expanded: true });
      }
      return;
    }
    if (payload.startsWith("tool.") && SHORTCUT_TOOLS.includes(payload.slice(5))) {
      // A tool's own shortcut closes it again; another's swaps it in place.
      toggle(payload.slice(5) as ToolKind);
      return;
    }
    if (payload === "browser.return" && queued) {
      const next = queued;
      queued = null;
      open(next.kind, { opener: next.opener, expanded: next.expanded });
      return;
    }
    if (payload === "browser.return-failed") queued = null;
    if (
      [
        "browser.settings",
        "browser.history",
        "browser.downloads",
        "browser.tasks",
        "browser.notes",
        "browser.time",
      ].includes(payload)
    )
      close();
  });
  if (owner !== generation) unsubscribe();
  else {
    stop = unsubscribe;
    initialized = true;
  }
}

export function init(): Promise<void> {
  if (initializing) return initializing;
  if (initialized) return Promise.resolve();
  const task = initialize(++generation);
  initializing = task;
  void task.then(
    () => {
      if (initializing === task) initializing = null;
    },
    () => {
      if (initializing === task) initializing = null;
    },
  );
  return task;
}

export function dispose() {
  generation++;
  initialized = false;
  initializing = null;
  queued = null;
  stop?.();
  stop = null;
  tool = null;
  expanded = false;
  opener = null;
}
