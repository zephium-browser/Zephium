import type { ToolKind } from "$session/tools.svelte";
import type { ToolHostProps } from "$session/tool-drafts.svelte";
import * as m from "$shared/i18n/messages";
import { toolGlyphs } from "$shared/ui/ToolGlyphs";
import {
  InboxIcon,
  UserCircleIcon,
  HistoryIcon,
  Bookmark02Icon,
  BubbleChatIcon,
} from "@hugeicons/core-free-icons";

/** What a view in the panel is given; Account and Inbox keep no drafts of their own. */
export type PanelHostProps = Omit<ToolHostProps, "tool"> & { tool: ToolKind };

export const tools = {
  notes: {
    title: m.tool_notes,
    description: m.tool_notes_help,
    empty: m.tool_notes_empty,
    icon: toolGlyphs.notes,
    load: () => import("./previews/NotesView.svelte"),
  },
  tasks: {
    title: m.tool_tasks,
    description: m.tool_tasks_help,
    empty: m.tool_tasks_empty,
    icon: toolGlyphs.tasks,
    load: () => import("./previews/TasksView.svelte"),
  },
  automations: {
    title: m.left_automations,
    description: m.automations_lede,
    empty: m.automations_none,
    icon: toolGlyphs.automations,
    load: () => import("./previews/AutomationsView.svelte"),
  },
  ai: {
    title: m.tool_zephium,
    description: m.tool_zephium_help,
    empty: m.tool_zephium,
    icon: BubbleChatIcon,
    load: () => import("./previews/ChatView.svelte"),
  },
  history: {
    title: m.browser_history_title,
    description: m.history_empty_help,
    empty: m.browser_history_empty,
    icon: HistoryIcon,
    load: () => import("./previews/HistoryView.svelte"),
  },
  downloads: {
    title: m.browser_downloads_title,
    description: m.browser_downloads_description,
    empty: m.browser_downloads_empty,
    icon: toolGlyphs.downloads,
    load: () => import("./previews/DownloadsView.svelte"),
  },
  bookmarks: {
    title: m.tool_bookmarks,
    description: m.tool_bookmarks_help,
    empty: m.bookmarks_empty,
    icon: Bookmark02Icon,
    load: () => import("./previews/BookmarksView.svelte"),
  },
  time: {
    title: m.tool_time,
    description: m.tool_time_help,
    empty: m.tool_time_empty,
    icon: toolGlyphs.time,
    load: () => import("./previews/TimeView.svelte"),
  },
  account: {
    title: m.account_menu,
    description: m.account_panel_signed_out_line,
    empty: m.account_menu,
    icon: UserCircleIcon,
    load: () => import("./previews/AccountView.svelte"),
  },
  inbox: {
    title: m.needs_you_title,
    description: m.needs_you_empty,
    empty: m.needs_you_empty,
    icon: InboxIcon,
    load: () => import("./previews/InboxView.svelte"),
  },
} satisfies Record<ToolKind, unknown>;
