import { commands } from "$shared/ipc/bindings";
import { settle } from "$domain/operations";
import { observe } from "$shared/lib/observe";

/** The three widths a person picks from: full, icons only, hidden. Work also
 *  holds the column at icons only while it is shown. */
export type SidebarMode = "default" | "compact" | "hidden";

/** What the toggle puts the column into. */
const PUT_AWAY: SidebarMode = "hidden";

/** The toolbar column at the window's left edge. Native's sidebar width is
 *  the whole left side, this column included. */
const TOOLBAR_WIDTH = 56;
/** Folded, the left side is the toolbar alone, holding the sidebar's marks. */
export const COMPACT_WIDTH = TOOLBAR_WIDTH;
/** The sidebar's own width beside the toolbar, as the person sets it. */
export const MIN_EXPANDED_WIDTH = 180;
export const MAX_EXPANDED_WIDTH = 460;

/**
 * Dragging the handle below this snaps to icons only, and dragging back out
 * of it snaps to the minimum expanded width. Nothing settles in the gap, so
 * the column is always one of its designed widths. Hiding is the toggle's.
 */
export const SNAP_THRESHOLD = 140;

/** A whole left side's width for a sidebar `side` wide. */
const total = (side: number) => TOOLBAR_WIDTH + side;

const MODE_SETTING = "sidebar.mode";
const WIDTH_SETTING = "sidebar.width";

let mode = $state.raw<SidebarMode>("default");
let desiredMode: SidebarMode = "default";
/** The width the toggle brings the column back to: the last one shown. */
let shownMode: Exclude<SidebarMode, "hidden"> = "default";
let expandedWidth = $state.raw(240);
let drag = $state.raw<{ mode: SidebarMode; expanded: number } | null>(null);
/** An open tool takes the sidebar's place at this width. */
let toolWidth = $state.raw<number | null>(null);
let resizeSettlement = $state(0);
// One ordering counter, seeded above every earlier owner: an earlier
// document, and an earlier copy of this module in the same document, which a
// module reloaded in place leaves behind with native still holding its count.
let resizeRevision = $state(Math.trunc((performance.timeOrigin + performance.now()) * 1024));
export const sidebarResizeRevision = () => resizeRevision;
export function claimSidebarResizeOwner() {
  return ++resizeRevision;
}
export const sidebarResizeActive = () => drag !== null;
export const sidebarResizeSettlement = () => resizeSettlement;

export const sidebarMode = () => mode;
export const isCompact = () => mode === "compact";
export const isHidden = () => mode === "hidden" && !held && !fullColumnShown();

let fullColumnHolds = $state(0);
export const fullColumnShown = () => fullColumnHolds > 0;

/** A destination that wants the column in view, such as the rail of Work,
 *  holds a hidden sidebar out for as long as it is shown. */
let held = $state.raw(false);
export function holdShown(value: boolean) {
  if (value === held) return;
  held = value;
  if (mode === "hidden") publish(true);
}
export const expanded = () => expandedWidth;
/** The gap between the column and a tool's panel floating beside it. */
export const PANEL_GAP = 8;

/** The whole left side's width, as native lays the page beside it. */
export const effectiveWidth = () =>
  fullColumnShown()
    ? total(expandedWidth)
    : toolWidth !== null
      ? total(toolWidth)
      : mode === "compact"
        ? COMPACT_WIDTH
        : // Hidden keeps its width: it comes back over the page at that width.
          total(expandedWidth);

/** The width an open tool takes in the sidebar's place, or null. */
export const toolShown = () => toolWidth;

/**
 * A tool takes the sidebar's place, or gives it back. The page beside the
 * left side slides to its new edge and is laid out once, at the end.
 */
export function holdTool(width: number | null) {
  const next = width === null ? null : Math.max(MIN_EXPANDED_WIDTH, Math.round(width));
  if (next === toolWidth) return;
  toolWidth = next;
  publish(true);
}

/** Tools stand in the sidebar's place, so none ever floats beside it. */
export const hasPanel = () => false;

function clampExpanded(value: number) {
  return Math.max(MIN_EXPANDED_WIDTH, Math.min(MAX_EXPANDED_WIDTH, Math.round(value)));
}

let persistedWidth: number | null = null;
let widthSaveRevision = 0;

function rememberWidth(value: number) {
  expandedWidth = value;
  if (value === persistedWidth) return;
  const revision = ++widthSaveRevision;
  // An in-flight write may replace the last confirmed width, even if it fails
  // to report back. Keep the displayed width retryable until storage confirms it.
  persistedWidth = null;
  void persistWidth(value, revision);
}

async function persistWidth(value: number, revision: number) {
  try {
    const result = await settle(commands.settingSet(WIDTH_SETTING, String(value)));
    if (result.outcome === "failed" || result.outcome === "rejected") return;
    const stored = await observe(commands.settingGet(WIDTH_SETTING), 1500);
    if (
      revision === widthSaveRevision &&
      stored.state === "received" &&
      stored.value === String(value)
    )
      persistedWidth = value;
  } catch {
    // A transport or readback failure leaves this width eligible for retry.
  }
}

/** Resolves a raw drag width, the whole left side's, to the designed shape it lands in. */
export function resolveDragWidth(value: number): { mode: SidebarMode; expanded: number } {
  if (!Number.isFinite(value)) return { mode: PUT_AWAY, expanded: expandedWidth };
  const side = value - TOOLBAR_WIDTH;
  if (side < SNAP_THRESHOLD) return { mode: "compact", expanded: expandedWidth };
  return { mode: "default", expanded: clampExpanded(side) };
}

/** The whole left side's width a drag lands at, snap and bounds included. */
export function landingWidth(value: number) {
  const landing = resolveDragWidth(value);
  return landing.mode === "default" ? total(landing.expanded) : COMPACT_WIDTH;
}

/** A hidden card's drag never snaps: it keeps a sidebar of at least the minimum. */
export const cardWidth = (value: number) => total(clampExpanded(value - TOOLBAR_WIDTH));
/** The bounds of the whole left side while the person drags its edge. */
export const CARD_MIN = total(MIN_EXPANDED_WIDTH);
export const DRAG_MAX = total(MAX_EXPANDED_WIDTH);

/**
 * Tells native the column's width. `travel` marks a deliberate change of
 * shape — a toggle or a snap — which the page slides with;
 * a drag in progress or a restored preference moves it without ceremony.
 */
function publish(travel = false) {
  resizeRevision++;
  if (drag) cancelSidebarResize();
  const width = effectiveWidth();
  void commands.sidebarSetWidth(width, travel, resizeRevision);
  void commands.sidebarSetHidden(isHidden());
}

export function applyDragWidth(value: number) {
  if (!Number.isFinite(value)) return;
  if (isHidden()) {
    const width = clampExpanded(value - TOOLBAR_WIDTH);
    if (drag && width === expandedWidth) return;
    if (drag) expandedWidth = width;
    else rememberWidth(width);
    void commands.sidebarSetWidth(total(width), false, resizeRevision);
    return;
  }
  if (drag) return;
  const next = resolveDragWidth(value);
  if (next.mode === mode && next.expanded === expandedWidth) {
    if (next.mode === "default") rememberWidth(next.expanded);
    return;
  }
  const modeChanged = next.mode !== mode;
  mode = next.mode;
  if (next.mode === "default") rememberWidth(next.expanded);
  desiredMode = mode;
  remember(mode);
  publish(modeChanged);
  if (modeChanged) save(mode);
}

export function beginSidebarResize() {
  if (drag) return;
  drag = { mode, expanded: expandedWidth };
}

export function finishSidebarResize(value: number) {
  if (!drag) return;
  drag = null;
  adoptResizeWidth(value);
  void commands.sidebarSetWidth(effectiveWidth(), !isHidden(), resizeRevision);
}

export function cancelSidebarResize() {
  const original = drag;
  drag = null;
  if (original?.mode === "hidden" && expandedWidth !== original.expanded) {
    expandedWidth = original.expanded;
    void commands.sidebarSetWidth(total(expandedWidth), false, resizeRevision);
  }
}

/** Native has admitted one final width (the whole left side's); adopt its
 *  display shape without another layout command. */
export function adoptResizeWidth(value: number, revision = resizeRevision) {
  if (revision !== resizeRevision) return;
  if (!Number.isFinite(value)) return;
  if (isHidden()) {
    drag = null;
    rememberWidth(clampExpanded(value - TOOLBAR_WIDTH));
    resizeSettlement++;
    return;
  }
  // A fast drag overshoots the bounds; it lands on the nearest one.
  const next = resolveDragWidth(Math.max(COMPACT_WIDTH, Math.min(DRAG_MAX, value)));
  const changed = next.mode !== mode;
  mode = next.mode;
  desiredMode = mode;
  remember(mode);
  rememberWidth(next.expanded);
  resizeSettlement++;
  if (changed) save(mode);
}

let resizeListenerInstalled = false;
function installResizeListener() {
  if (resizeListenerInstalled) return;
  resizeListenerInstalled = true;
  window.addEventListener("zephium:sidebar-resize-progress", (event) => {
    if (!(event instanceof CustomEvent) || !event.detail || typeof event.detail !== "object")
      return;
    const { width, revision, active } = event.detail;
    if (revision !== resizeRevision || !isHidden() || !Number.isFinite(width)) return;
    if (active === true) {
      beginSidebarResize();
      expandedWidth = clampExpanded(width - TOOLBAR_WIDTH);
    } else if (active === false) cancelSidebarResize();
  });
  window.addEventListener("zephium:sidebar-width-selected", (event) => {
    if (!(event instanceof CustomEvent) || !event.detail || typeof event.detail !== "object")
      return;
    const { width, revision } = event.detail;
    if (typeof width === "number" && typeof revision === "number")
      adoptResizeWidth(width, revision);
  });
}

// The shape this column last saved, until the store reports it back. Values
// arriving meanwhile are the store catching up with saves made here, not a
// change from elsewhere: adopting them would snap the column back to a shape
// it has already left. A save whose report never comes stops counting.
let saving: { mode: SidebarMode; timer: ReturnType<typeof setTimeout> } | null = null;

function save(next: SidebarMode) {
  if (saving) clearTimeout(saving.timer);
  saving = { mode: next, timer: setTimeout(() => (saving = null), 2000) };
  void commands.settingSet(MODE_SETTING, next);
}

const remember = (next: SidebarMode) => {
  if (next !== "hidden") shownMode = next;
};

/** A stored preference reached this column: from here, or from elsewhere. */
export function adoptMode(stored: SidebarMode) {
  const next = stored;
  if (saving) {
    if (next === saving.mode) {
      clearTimeout(saving.timer);
      saving = null;
    }
    return;
  }
  cancelSidebarResize();
  if (next === mode) return;
  mode = next;
  desiredMode = next;
  remember(next);
  publish();
}

export function setMode(next: SidebarMode) {
  cancelSidebarResize();
  if (next === mode) return;
  mode = next;
  desiredMode = next;
  remember(next);
  publish(true);
  save(next);
}

/**
 * Shows the full column for a moment without touching the preference. The
 * returned function puts the rail back, unless a shape was chosen meanwhile.
 */
export function expandBriefly({ fullColumn = false }: { fullColumn?: boolean } = {}): () => void {
  cancelSidebarResize();
  // A chooser needs the browser list even beside a mounted tool panel.
  if (fullColumn) {
    if (++fullColumnHolds === 1) publish(true);
    let released = false;
    return () => {
      if (released) return;
      released = true;
      if (--fullColumnHolds === 0) publish(true);
    };
  }
  const away = mode;
  if (away === "default") return () => {};
  mode = "default";
  publish(true);
  return () => {
    if (mode !== "default" || desiredMode !== away) return;
    cancelSidebarResize();
    mode = away;
    publish(true);
  };
}

/** Hides the column, or brings it back at the width it was last shown at. */
export function toggleMode() {
  cancelSidebarResize();
  desiredMode = desiredMode === PUT_AWAY ? shownMode : PUT_AWAY;
  setMode(desiredMode);
}

/**
 * Adopts the persisted mode and expanded width. The width is published afterwards so native
 * layout matches the restored shape on the first paint rather than after the
 * first interaction.
 */
export async function init(): Promise<void> {
  installResizeListener();
  try {
    const [stored, width] = await Promise.all([
      commands.settingGet(MODE_SETTING).catch(() => null),
      commands.settingGet(WIDTH_SETTING).catch(() => null),
    ]);
    const restored = Number(width);
    if (
      Number.isInteger(restored) &&
      restored >= MIN_EXPANDED_WIDTH &&
      restored <= MAX_EXPANDED_WIDTH &&
      String(restored) === width
    ) {
      expandedWidth = restored;
      persistedWidth = restored;
    }
    if (stored === "compact" || stored === "hidden") {
      mode = stored;
      desiredMode = mode;
      remember(mode);
    }
  } catch {
    // A missing or unreadable preference is not a startup failure; the
    // default shape is always valid.
  }
  publish();
}
