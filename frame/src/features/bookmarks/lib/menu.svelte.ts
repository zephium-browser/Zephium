import type { BookmarkView } from "$shared/ipc/bindings";
import { commands } from "$shared/ipc/bindings";
import { bookmarksChrome } from "./chrome.svelte";
import { bookmarkSave } from "./save.svelte";

/** The quick-access favorites popover shared by the top bar and the sidebar. */
class BookmarksMenuState {
  open = $state(false);
  anchor = $state<DOMRect | null>(null);
  query = $state("");
  folder = $state<string | null>(null);
  active = $state(0);

  toggle(button: HTMLElement | null) {
    if (this.open) {
      this.close();
      return;
    }
    this.anchor = button?.getBoundingClientRect() ?? null;
    this.query = "";
    this.folder = null;
    this.active = 0;
    this.open = true;
    bookmarksChrome.ensure();
    void bookmarksChrome.refresh();
  }

  close() {
    this.open = false;
    this.anchor = null;
  }

  edit(item: BookmarkView, anchor: DOMRect | null) {
    this.close();
    bookmarkSave.openItem(anchor, item);
  }

  async remove(item: BookmarkView) {
    const profile = bookmarksChrome.profile;
    if (!profile || item.url === null) return;
    try {
      await commands.bookmarkCall(profile, { kind: "remove", id: item.id, recursive: false });
      bookmarksChrome.changed();
    } catch {
      /* a failed delete leaves the list as it was */
    }
  }
}

export const bookmarksMenu = new BookmarksMenuState();
