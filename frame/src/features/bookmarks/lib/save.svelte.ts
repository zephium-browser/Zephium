import type { BookmarkError, BookmarkView } from "$shared/ipc/bindings";
import { commands } from "$shared/ipc/bindings";
import { bookmarksChrome } from "./chrome.svelte";

/** An index past any folder's end: native places the bookmark last. */
const APPEND = 0xffff_ffff;

type SavePage = { url: string; title: string };

/**
 * The compact Add/Edit bookmark popover shared by the star, Ctrl+D and the
 * favorites menu. Opening on an unsaved page saves it first (so the star
 * fills at once) and then lets the title, folder or address be edited.
 */
class BookmarkSaveState {
  open = $state(false);
  anchor = $state<DOMRect | null>(null);
  bookmarkId = $state<string | null>(null);
  title = $state("");
  url = $state("");
  folder = $state<string | null>(null);
  originalFolder = $state<string | null>(null);
  creatingFolder = $state(false);
  newFolderName = $state("");
  busy = $state(false);
  error = $state<BookmarkError | null>(null);
  page = $state<SavePage | null>(null);

  private fill(item: BookmarkView) {
    this.bookmarkId = item.id;
    this.title = item.title;
    this.url = item.url ?? "";
    this.folder = item.parent;
    this.originalFolder = item.parent;
    this.creatingFolder = false;
    this.newFolderName = "";
    this.page = item.url ? { url: item.url, title: item.title } : null;
    this.error = null;
  }

  private reset() {
    this.open = false;
    this.anchor = null;
    this.bookmarkId = null;
    this.busy = false;
    this.error = null;
    this.creatingFolder = false;
    this.newFolderName = "";
  }

  close() {
    this.reset();
  }

  /** Opens the editor for a bookmark already known to the chrome. */
  openItem(anchor: DOMRect | null, item: BookmarkView) {
    if (this.open && this.bookmarkId === item.id) {
      this.reset();
      return;
    }
    this.reset();
    this.fill(item);
    this.anchor = anchor;
    this.open = true;
  }

  /** Opens the editor for the page in front; saves it first when new. */
  async openPage(anchor: DOMRect | null, page: SavePage) {
    const profile = bookmarksChrome.profile;
    if (!profile) return;
    if (this.open && this.page?.url === page.url) {
      this.reset();
      return;
    }
    this.reset();
    this.anchor = anchor;
    this.page = page;
    this.title = page.title || page.url;
    this.url = page.url;
    this.open = true;
    this.busy = true;
    try {
      const existing = await commands.bookmarkCall(profile, { kind: "lookup", url: page.url });
      const found = existing.kind === "results" ? (existing.items[0] ?? null) : null;
      if (found) {
        this.fill(found);
        this.busy = false;
        return;
      }
      if (existing.kind === "error") {
        this.error = existing.error;
        this.busy = false;
        return;
      }
      const added = await commands.bookmarkCall(profile, {
        kind: "add_link",
        parent: null,
        title: page.title,
        url: page.url,
      });
      if (added.kind === "saved" && added.id) {
        this.bookmarkId = added.id;
        const read = await commands.bookmarkCall(profile, { kind: "lookup", url: page.url });
        const item = read.kind === "results" ? (read.items[0] ?? null) : null;
        if (item) this.fill(item);
        else this.folder = null;
        this.originalFolder = this.folder;
        bookmarksChrome.changed();
      } else if (added.kind === "error") {
        this.error = added.error;
      } else {
        this.error = "unavailable";
      }
    } catch {
      this.error = "unavailable";
    }
    this.busy = false;
  }

  async save() {
    const profile = bookmarksChrome.profile;
    const id = this.bookmarkId;
    if (!profile || !id || this.busy) return;
    const title = this.title.trim();
    if (!title) {
      this.error = "invalid";
      return;
    }
    this.busy = true;
    this.error = null;
    try {
      let folder = this.folder;
      if (this.creatingFolder) {
        const name = this.newFolderName.trim();
        if (!name) {
          this.error = "invalid";
          this.busy = false;
          return;
        }
        const made = await commands.bookmarkCall(profile, {
          kind: "add_folder",
          parent: null,
          title: name,
        });
        if (made.kind === "saved" && made.id) folder = made.id;
        else {
          this.error = made.kind === "error" ? made.error : "unavailable";
          this.busy = false;
          return;
        }
      }
      const updated = await commands.bookmarkCall(profile, {
        kind: "update",
        id,
        title,
        url: this.url.trim() ? this.url.trim() : null,
      });
      if (updated.kind === "error") {
        this.error = updated.error;
        this.busy = false;
        return;
      }
      if (folder !== this.originalFolder) {
        const moved = await commands.bookmarkCall(profile, {
          kind: "move",
          id,
          parent: folder,
          index: APPEND,
        });
        if (moved.kind === "error") {
          this.error = moved.error;
          this.busy = false;
          return;
        }
      }
      this.reset();
      bookmarksChrome.changed();
    } catch {
      this.error = "unavailable";
      this.busy = false;
    }
  }

  async remove() {
    const profile = bookmarksChrome.profile;
    const id = this.bookmarkId;
    if (!profile || !id || this.busy) return;
    this.busy = true;
    try {
      await commands.bookmarkCall(profile, { kind: "remove", id, recursive: false });
      this.reset();
      bookmarksChrome.changed();
    } catch {
      this.busy = false;
    }
  }
}

export const bookmarkSave = new BookmarkSaveState();
