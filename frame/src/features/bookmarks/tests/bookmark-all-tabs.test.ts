import { describe, expect, it, vi } from "vitest";
import type { BookmarkCall, BookmarkResponse } from "$shared/ipc/bindings";
import {
  bookmarkableTabs,
  readBookmarkFolders,
  saveBookmarkFolder,
} from "../lib/bookmark-all-tabs";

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

  it("rejects blank names and tabs with no eligible pages without writing", async () => {
    const call = vi.fn();
    await expect(saveBookmarkFolder("profile-a", pages, "  ", null, call)).resolves.toBe("failed");
    await expect(saveBookmarkFolder("profile-a", [pages[1]!], "Reading", null, call)).resolves.toBe(
      "failed",
    );
    expect(call).not.toHaveBeenCalled();
  });

  it("stops when the folder write is not saved", async () => {
    const call = vi.fn(async (): Promise<BookmarkResponse> => ({
      kind: "error",
      error: "capacity",
    }));
    await expect(saveBookmarkFolder("profile-a", pages, "Reading", null, call)).resolves.toBe(
      "failed",
    );
    expect(call).toHaveBeenCalledTimes(1);
  });

  it("stops after the first failed link write", async () => {
    const call = vi.fn(
      async (_profile: string, request: BookmarkCall): Promise<BookmarkResponse> => {
        if (request.kind === "add_folder") return { kind: "saved", id: "folder-1" };
        return { kind: "error", error: "capacity" };
      },
    );
    await expect(saveBookmarkFolder("profile-a", pages, "Reading", null, call)).resolves.toBe(
      "failed",
    );
    expect(call).toHaveBeenCalledTimes(2);
  });

  it("converts thrown bookmark calls into a failed result", async () => {
    const call = vi.fn(async () => {
      throw new Error("offline");
    });
    await expect(saveBookmarkFolder("profile-a", pages, "Reading", null, call)).resolves.toBe(
      "failed",
    );
  });

  it("lists only unique folder destinations and stops at non-listing responses", async () => {
    const call = vi.fn(
      async (_profile: string, request: BookmarkCall): Promise<BookmarkResponse> => {
        if (request.kind !== "list") return { kind: "error", error: "invalid" };
        if (request.folder === null) {
          return {
            kind: "listing",
            folder: null,
            path: [],
            items: [
              {
                id: "same",
                title: "Link",
                url: "https://example.com",
                icon: null,
                children: 0,
                parent: null,
              },
              { id: "same", title: "Duplicate", url: null, icon: null, children: 0, parent: null },
              { id: "folder", title: "Folder", url: null, icon: null, children: 1, parent: null },
            ],
          };
        }
        return {
          kind: "listing",
          folder: "folder",
          path: [],
          items: [
            {
              id: "folder",
              title: "Folder again",
              url: null,
              icon: null,
              children: 0,
              parent: null,
            },
          ],
        };
      },
    );
    await expect(readBookmarkFolders("profile-a", call)).resolves.toEqual([
      { id: "folder", title: "Folder", depth: 0 },
    ]);

    const broken = vi.fn(
      async (_profile: string, request: BookmarkCall): Promise<BookmarkResponse> =>
        request.kind === "list" && request.folder === null
          ? {
              kind: "listing",
              folder: null,
              path: [],
              items: [
                { id: "folder", title: "Folder", url: null, icon: null, children: 1, parent: null },
              ],
            }
          : { kind: "error", error: "unavailable" },
    );
    await expect(readBookmarkFolders("profile-a", broken)).resolves.toBeNull();
  });

  it("keeps destinations through UI depth 29", async () => {
    const call = vi.fn(
      async (_profile: string, request: BookmarkCall): Promise<BookmarkResponse> => {
        if (request.kind !== "list") return { kind: "error", error: "invalid" };
        const depth = request.folder === null ? 0 : Number(request.folder.slice(1)) + 1;
        return {
          kind: "listing",
          folder: request.folder,
          path: [],
          items: [
            {
              id: `f${depth}`,
              title: `Folder ${depth}`,
              url: null,
              icon: null,
              children: depth < 30 ? 1 : 0,
              parent: request.folder,
            },
          ],
        };
      },
    );
    const folders = await readBookmarkFolders("profile-a", call);
    expect(folders?.at(-1)).toEqual({ id: "f29", title: "Folder 29", depth: 29 });
    expect(folders).toHaveLength(30);
  });
});
