import { SvelteURL } from "svelte/reactivity";
import type { BookmarkError, BookmarkView } from "$shared/ipc/bindings";
import { commands } from "$shared/ipc/bindings";

/**
 * The profile's bookmarks as the chrome (star, favorites menu, bar) reads
 * them. One flat list loaded through `all`, refreshed on every native
 * `bookmarks.changed` broadcast, plus the bookmark that holds the active
 * address for the star's filled state.
 */
class BookmarksChrome {
  profile = $state<string | null>(null);
  /** Bumped on every native change so dependent reads reload. */
  revision = $state(0);
  items = $state.raw<BookmarkView[]>([]);
  loading = $state(false);
  error = $state<BookmarkError | null>(null);
  /** The bookmark holding the active page's address, if any. */
  current = $state.raw<BookmarkView | null>(null);

  private loadSeq = 0;
  private loadedProfile: string | null = null;
  private loadedRevision = -1;
  private lookupSeq = 0;
  private lookupUrl: string | null = null;
  private lookupRevision = -1;

  setProfile(profile: string | null) {
    if (profile === this.profile) return;
    this.profile = profile;
    this.items = [];
    this.current = null;
    this.error = null;
    this.loadedProfile = null;
    this.loadedRevision = -1;
    this.lookupUrl = null;
    this.lookupRevision = -1;
    if (profile) void this.refresh();
  }

  /** A bookmark changed anywhere (this window or another surface). */
  changed() {
    this.revision += 1;
    this.loadedRevision = -1;
    this.lookupRevision = -1;
    if (this.profile) void this.refresh();
  }

  ensure() {
    if (!this.profile) return;
    if (this.loadedProfile !== this.profile || this.loadedRevision !== this.revision)
      void this.refresh();
  }

  async refresh() {
    const profile = this.profile;
    if (!profile) return;
    const seq = ++this.loadSeq;
    const revision = this.revision;
    this.loading = true;
    try {
      const response = await commands.bookmarkCall(profile, { kind: "all" });
      if (seq !== this.loadSeq || profile !== this.profile) return;
      if (response.kind === "results") {
        this.items = response.items;
        this.error = null;
        this.loadedProfile = profile;
        this.loadedRevision = revision;
      } else if (response.kind === "error") {
        this.error = response.error;
      }
    } catch {
      if (seq === this.loadSeq) this.error = "unavailable";
    } finally {
      if (seq === this.loadSeq) this.loading = false;
    }
  }

  /** Resolves the star for `url`; null clears it (non-web pages, private). */
  async lookup(url: string | null) {
    const profile = this.profile;
    const revision = this.revision;
    if (!profile || !url) {
      this.lookupSeq += 1;
      this.current = null;
      this.lookupUrl = null;
      this.lookupRevision = revision;
      return;
    }
    if (this.lookupUrl === url && this.lookupRevision === revision) return;
    this.lookupUrl = url;
    this.lookupRevision = revision;
    const seq = ++this.lookupSeq;
    try {
      const response = await commands.bookmarkCall(profile, { kind: "lookup", url });
      if (seq !== this.lookupSeq || profile !== this.profile) return;
      if (response.kind === "results") this.current = response.items[0] ?? null;
      else if (response.kind === "error") this.current = null;
    } catch {
      if (seq === this.lookupSeq) this.current = null;
    }
  }
}

export const bookmarksChrome = new BookmarksChrome();

export function linkItems(items: BookmarkView[]): BookmarkView[] {
  return items.filter((item) => item.url !== null);
}

export function folderItems(items: BookmarkView[]): BookmarkView[] {
  return items.filter((item) => item.url === null);
}

export function folderName(items: BookmarkView[], id: string | null): string | null {
  if (id === null) return null;
  return items.find((item) => item.id === id && item.url === null)?.title ?? null;
}

export function hostOf(url: string): string {
  try {
    return new SvelteURL(url).host.replace(/^www\./u, "");
  } catch {
    return url;
  }
}
