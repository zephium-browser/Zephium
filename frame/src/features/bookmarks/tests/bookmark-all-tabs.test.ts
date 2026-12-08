import { describe, expect, it, vi } from "vitest";
import type { BookmarkCall, BookmarkResponse } from "$shared/ipc/bindings";
import { bookmarkableTabs, saveBookmarkFolder } from "../lib/bookmark-all-tabs";

const pages = [
  { title: "First", url: "https://example.com/first", content: "web" as const },
  { title: "Settings", url: null, content: "settings" as const },
  { title: "Internal", url: "zephium://settings", content: "web" as const },
  { title: "Credential URL", url: "https://user:pass@example.com/", content: "web" as const },
  { title: "Second", url: "https://example.com/second", content: "web" as const },
];

describe("Bookmark All Tabs", () => {
  it("keeps eligible tabs in their original order", () => {
    expect(bookmarkableTabs(pages).map((page) => page.title)).toEqual(["First", "Second"]);
  });

  it("creates the chosen folder and saves pages in order under the selected profile", async () => {
    const call = vi.fn(
      async (_profile: string, request: BookmarkCall): Promise<BookmarkResponse> =>
        request.kind === "add_folder"
          ? { kind: "saved", id: "folder-1" }
          : { kind: "saved", id: `link-${call.mock.calls.length}` },
    );
    await expect(
      saveBookmarkFolder("profile-a", pages, " Reading ", "parent-1", call),
    ).resolves.toBe("saved");
    expect(call.mock.calls).toEqual([
      ["profile-a", { kind: "add_folder", parent: "parent-1", title: "Reading" }],
      [
        "profile-a",
        {
          kind: "add_link",
          parent: "folder-1",
          title: "First",
          url: "https://example.com/first",
        },
      ],
      [
        "profile-a",
        {
          kind: "add_link",
          parent: "folder-1",
          title: "Second",
          url: "https://example.com/second",
        },
      ],
    ]);
  });

  it("does not write when the dialog is cancelled", async () => {
    const call = vi.fn();
    await expect(saveBookmarkFolder("profile-a", pages, null, null, call)).resolves.toBe(
      "cancelled",
    );
    expect(call).not.toHaveBeenCalled();
  });
});
