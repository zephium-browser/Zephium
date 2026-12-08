import type { BookmarkCall, BookmarkResponse, TabView } from "$shared/ipc/bindings";
import { commands } from "$shared/ipc/bindings";

export type BookmarkableTab = Pick<TabView, "title" | "url" | "content">;
export type BookmarkCallFn = (profile: string, call: BookmarkCall) => Promise<BookmarkResponse>;

export function bookmarkableTabs(tabs: readonly BookmarkableTab[]): BookmarkableTab[] {
  return tabs.filter((tab) => {
    if ((tab.content ?? "web") !== "web" || !tab.url) return false;
    try {
      const url = new URL(tab.url);
      return (
        (url.protocol === "http:" || url.protocol === "https:") &&
        url.username === "" &&
        url.password === "" &&
        new TextEncoder().encode(tab.url).length <= 8 * 1024
      );
    } catch {
      return false;
    }
  });
}

export async function saveBookmarkFolder(
  profile: string,
  tabs: readonly BookmarkableTab[],
  name: string | null,
  parent: string | null,
  call: BookmarkCallFn = commands.bookmarkCall,
): Promise<"saved" | "cancelled" | "failed"> {
  const title = name?.trim();
  const pages = bookmarkableTabs(tabs);
  if (name === null) return "cancelled";
  if (!title || pages.length === 0) return "failed";

  try {
    const folder = await call(profile, { kind: "add_folder", parent, title });
    if (folder.kind !== "saved" || folder.id === null) return "failed";
    for (const page of pages) {
      const saved = await call(profile, {
        kind: "add_link",
        parent: folder.id,
        title: page.title,
        url: page.url!,
      });
      if (saved.kind !== "saved") return "failed";
    }
    return "saved";
  } catch {
    return "failed";
  }
}
