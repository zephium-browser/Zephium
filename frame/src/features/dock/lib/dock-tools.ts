import * as m from "$shared/i18n/messages";
import {
  BubbleChatIcon,
  Bookmark02Icon,
  CheckListIcon,
  Download01Icon,
  HistoryIcon,
  HourglassIcon,
  Note01Icon,
} from "@hugeicons/core-free-icons";
import type { IconSvgElement } from "@hugeicons/svelte";
import type { ToolKind } from "$session/tools.svelte";

/** The menu's first group: the things you make and your time. */
export const MAKE_TOOLS = ["tasks", "notes", "ai", "time"] as const satisfies readonly ToolKind[];
/** The second: what happened and what you keep. Settings closes the menu after it. */
export const RECORD_TOOLS = [
  "history",
  "downloads",
  "bookmarks",
] as const satisfies readonly ToolKind[];

type MenuTool = (typeof MAKE_TOOLS)[number] | (typeof RECORD_TOOLS)[number];

/**
 * How a tool is drawn in the menu. The art matches the panel's own header, so
 * a row and the panel it opens can never disagree about what a tool is.
 */
const PRESENTATION: Record<MenuTool, { icon: IconSvgElement; label: () => string }> = {
  tasks: { icon: CheckListIcon, label: m.tool_tasks },
  notes: { icon: Note01Icon, label: m.tool_notes },
  ai: { icon: BubbleChatIcon, label: m.tool_ai_chat },
  time: { icon: HourglassIcon, label: m.tool_time_focus },
  history: { icon: HistoryIcon, label: m.menu_history },
  downloads: { icon: Download01Icon, label: m.menu_downloads },
  bookmarks: { icon: Bookmark02Icon, label: m.tool_bookmarks },
};

export const toolPresentation = (kind: MenuTool) => PRESENTATION[kind];
