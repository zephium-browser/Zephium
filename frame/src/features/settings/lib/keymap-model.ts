import * as m from "$shared/i18n/messages";
import type { KeymapEntry } from "$domain/keymap";

/** Native titles are English menu labels; the frame shows its own, so they
 *  translate with the rest of the interface. Native's title is the fallback
 *  for a command added before its string. */
const TITLES: Record<string, () => string> = {
  "browser.settings": m.command_browser_settings,
  "tab.new": m.command_tab_new,
  "window.newPrivate": m.command_window_new_private,
  "window.newMini": m.command_window_new_mini,
  "mini.openInMain": m.command_mini_open_in_main,
  "mini.keepOnTop": m.command_mini_keep_on_top,
  "window.closePrivate": m.command_window_close_private,
  "window.togglePrivate": m.command_window_toggle_private,
  "window.showRegular": m.command_window_show_regular,
  "window.showPrivate": m.command_window_show_private,
  "note.new": m.command_note_new,
  "split.choose": m.command_split_choose,
  "page.save": m.command_page_save,
  "page.print": m.command_page_print,
  "page.viewSource": m.command_page_view_source,
  "page.togglePreview": m.native_toggle_responsive_preview,
  "page.rotatePreview": m.native_rotate_responsive_preview,
  "page.previewPhone": m.native_preview_phone_390_844,
  "page.previewLargePhone": m.native_preview_large_phone_412_915,
  "page.previewTablet": m.native_preview_tablet_768_1024,
  "page.devtools": m.command_page_devtools,
  "tab.close": m.command_tab_close,
  "page.copyLink": m.command_page_copy_link,
  "page.autofillPassword": m.command_page_autofill_password,
  "find.show": m.command_find_show,
  "find.next": m.command_find_next,
  "find.previous": m.command_find_previous,
  "sidebar.toggleCompact": m.command_sidebar_compact,
  "nav.reload": m.command_nav_reload,
  "nav.hardReload": m.command_nav_hard_reload,
  "nav.reload.alt": m.command_nav_reload_alternate,
  "nav.hardReload.alt": m.command_nav_hard_reload_alternate,
  "nav.hardReload.alt2": m.command_nav_hard_reload_alternate_2,
  "page.devtools.alt": m.command_page_devtools_alternate,
  "window.fullscreen": m.command_window_fullscreen,
  "nav.back.alt": m.command_nav_back_alternate,
  "nav.forward.alt": m.command_nav_forward_alternate,
  "tab.next.alt": m.command_tab_next_alternate,
  "tab.previous.alt": m.command_tab_previous_alternate,
  "settings.clearData": m.command_settings_clear_data,
  "nav.stop": m.command_nav_stop,
  "url.focus": m.command_url_focus,
  "url.focus.alt": m.command_url_focus_alternate,
  "zoom.in": m.command_zoom_in,
  "zoom.out": m.command_zoom_out,
  "zoom.reset": m.command_zoom_reset,
  "nav.home": m.command_nav_home,
  "nav.back": m.command_nav_back,
  "nav.forward": m.command_nav_forward,
  "tab.reopen": m.command_tab_reopen,
  "browser.history": m.command_browser_history,
  "tab.next": m.command_tab_next,
  "tab.previous": m.command_tab_previous,
  "tab.recent.next": m.command_tab_recent_next,
  "tab.recent.previous": m.command_tab_recent_previous,
  "tab.above": m.command_tab_above,
  "tab.below": m.command_tab_below,
  "space.next": m.command_space_next,
  "space.previous": m.command_space_previous,
  "profile.next": m.command_profile_next,
  "profile.previous": m.command_profile_previous,
  "tool.downloads": m.command_tool_downloads,
  "bookmark.add": m.command_bookmark_add,
  "tool.bookmarks": m.command_tool_bookmarks,
  "browser.tasks": m.command_browser_tasks,
  "browser.notes": m.command_browser_notes,
  "settings.shortcuts": m.command_settings_shortcuts,
  "tab.select.last": m.command_tab_select_last,
  "work.dictate": m.command_work_dictate,
  "theme.system": m.command_theme_system,
  "theme.light": m.command_theme_light,
  "theme.dark": m.command_theme_dark,
};

export function commandTitle(entry: Pick<KeymapEntry, "id" | "title">): string {
  const position = /^tab\.select\.(\d)$/u.exec(entry.id)?.[1];
  if (position) return m.command_tab_select({ number: position });
  const space = /^space\.select\.(\d)$/u.exec(entry.id)?.[1];
  if (space) return m.command_space_select({ number: space });
  return TITLES[entry.id]?.() ?? entry.title;
}

export type KeymapSection = { id: string; title: string; entries: KeymapEntry[] };

const tabCommand = (entry: KeymapEntry) => entry.id.startsWith("tab.");
const viewKey = (entry: KeymapEntry) =>
  entry.group === "keys" &&
  /^(nav\.(reload|hardReload)|page\.devtools|window\.fullscreen|url\.focus)/u.test(entry.id);
const historyKey = (entry: KeymapEntry) => /^nav\.(back|forward)\.alt$/u.test(entry.id);

/** A second key, or a window key, the platform has no default for is not offered. */
const absentHere = (entry: KeymapEntry) =>
  (/\.alt\d?$/u.test(entry.id) || entry.id === "window.fullscreen") &&
  !entry.default_accelerator &&
  !entry.accelerator;

const SECTIONS: { id: string; title: () => string; holds: (entry: KeymapEntry) => boolean }[] = [
  {
    id: "browser",
    title: m.keymap_group_browser,
    holds: (entry) =>
      ["app", "file", "edit", "bookmarks", "help"].includes(entry.group) ||
      (entry.group === "window" && !tabCommand(entry)) ||
      // A mini window is a browser window, not a tab, so its keys live here.
      entry.id.startsWith("mini.") ||
      entry.id === "settings.clearData",
  },
  {
    id: "tabs",
    title: m.keymap_group_tabs,
    holds: (entry) => (entry.group === "window" || entry.group === "keys") && tabCommand(entry),
  },
  { id: "spaces", title: m.keymap_group_spaces, holds: (entry) => entry.id.startsWith("space.") },
  {
    id: "profiles",
    title: m.keymap_group_profiles,
    holds: (entry) => entry.id.startsWith("profile."),
  },
  {
    id: "view",
    title: m.keymap_group_view,
    holds: (entry) => entry.group === "view" || viewKey(entry),
  },
  {
    id: "history",
    title: m.keymap_group_history,
    holds: (entry) => entry.group === "history" || historyKey(entry),
  },
  { id: "work", title: m.keymap_group_work, holds: (entry) => entry.id.startsWith("work.") },
  {
    id: "appearance",
    title: m.keymap_group_appearance,
    holds: (entry) => entry.group === "global",
  },
];

/** The rebindable commands, in the order Keyboard settings lists them. The
 *  launcher has its own recorder, Work keys are fixed to the pane, and none
 *  of Work's are offered while Work and AI are off. */
export function keymapSections(
  entries: readonly KeymapEntry[],
  offered: (command: string) => boolean = () => true,
): KeymapSection[] {
  return SECTIONS.map((section) => ({
    id: section.id,
    title: section.title(),
    entries: entries.filter(
      (entry) =>
        entry.customizable && section.holds(entry) && offered(entry.id) && !absentHere(entry),
    ),
  })).filter((section) => section.entries.length > 0);
}
