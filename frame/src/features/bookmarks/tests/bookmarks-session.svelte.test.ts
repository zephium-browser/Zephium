import { beforeEach, describe, expect, it, vi } from "vitest";
import type { BookmarkResponse, BookmarkView } from "$shared/ipc/bindings";

const native = vi.hoisted(() => ({ call: vi.fn() }));
vi.mock("$shared/ipc/bindings", async () => {
  const { mockBindings } = await import("$shared/testing/bindings");
  return mockBindings({ bookmarkCall: native.call });
});

const view = (id: string, title: string, url: string | null = null): BookmarkView => ({
  id,
  title,
  url,
  icon: null,
  children: 0,
  parent: null,
});
const listing = (
  folder: string | null,
  items: BookmarkView[],
  title = "Folder",
): BookmarkResponse => ({
  kind: "listing",
  folder,
  path: folder ? [{ id: folder, title }] : [],
  items,
});

beforeEach(() => {
  vi.resetAllMocks();
  vi.useRealTimers();
});

describe("bookmarks session", () => {
  it("retries a reveal in its containing folder and keeps the selected bookmark", async () => {
    const { BookmarksSession } = await import("../lib/bookmarks-session.svelte");
    const session = new BookmarksSession("profile");
    native.call
      .mockRejectedValueOnce(new Error("offline"))
      .mockResolvedValueOnce(listing("4", [view("9", "Resume")]));
    await session.reveal("9");
    await session.retry();
    expect(native.call).toHaveBeenLastCalledWith("profile", { kind: "reveal", id: "9" });
    expect(session.folder).toBe("4");
    expect(session.highlighted).toBe("9");
    expect(session.error).toBeNull();
  });

  it("a newer search replaces a failed request even before the debounce expires", async () => {
    vi.useFakeTimers();
    const { BookmarksSession } = await import("../lib/bookmarks-session.svelte");
    const session = new BookmarksSession("profile");
    native.call
      .mockResolvedValueOnce({ kind: "error", error: "unavailable" })
      .mockResolvedValueOnce({ kind: "results", items: [view("2", "Essay")] });
    await session.start("old");
    session.search("Essay");
    await session.retry();
    await vi.advanceTimersByTimeAsync(200);
    expect(native.call).toHaveBeenCalledTimes(2);
    expect(native.call).toHaveBeenLastCalledWith("profile", { kind: "search", query: "Essay" });
    expect(session.items.map((row) => row.id)).toEqual(["2"]);
  });

  it("retries a search that returned a breadcrumb instead of a bookmark", async () => {
    const { BookmarksSession } = await import("../lib/bookmarks-session.svelte");
    const session = new BookmarksSession("profile");
    const item = view("2", "Essay", "https://example.test/essay");
    native.call
      .mockResolvedValueOnce({ kind: "results", items: [{ id: item.id, title: item.title }] })
      .mockResolvedValueOnce({ kind: "results", items: [item] });
    await session.start("Essay");
    expect(session.error).toBe("unavailable");
    expect(session.items).toEqual([]);
    await session.retry();
    expect(session.items).toEqual([item]);
    expect(native.call).toHaveBeenLastCalledWith("profile", { kind: "search", query: "Essay" });
    session.stop();
  });

  it.each([
    null,
    { kind: "saved", id: null },
    { kind: "listing", folder: null, path: null, items: [] },
    listing("different", []),
    { kind: "listing", folder: null, path: [], items: [{ id: "2", title: "Folder" }] },
    { kind: "listing", folder: null, path: [], items: [{ ...view("2", "Folder"), parent: 4 }] },
    { kind: "listing", folder: null, path: [], items: [{ ...view("2", "Folder"), url: false }] },
    listing(null, [{ ...view("2", "Folder"), children: -1 }]),
    {
      kind: "listing",
      folder: null,
      path: [],
      items: [{ ...view("2", "Page"), icon: { origin: "site" } }],
    },
    listing(null, [view("2", "Essay"), view("2", "Duplicate")]),
  ])("a malformed reply does not turn a failed read into an empty folder (%#)", async (bad) => {
    const { BookmarksSession } = await import("../lib/bookmarks-session.svelte");
    const session = new BookmarksSession("profile");
    native.call.mockResolvedValueOnce(bad).mockResolvedValueOnce(listing(null, []));
    await session.open(null);
    expect(session.error).toBe("unavailable");
    expect(session.empty).toBe(false);
    await session.retry();
    expect(session.empty).toBe(true);
  });

  it("a stopped panel cannot refresh an old profile after the retry lands", async () => {
    const { BookmarksSession } = await import("../lib/bookmarks-session.svelte");
    const session = new BookmarksSession("profile");
    let finish!: (reply: BookmarkResponse) => void;
    native.call
      .mockRejectedValueOnce(new Error("offline"))
      .mockReturnValueOnce(new Promise<BookmarkResponse>((resolve) => (finish = resolve)));
    await session.start("old");
    const reading = session.retry();
    await session.retry();
    session.stop();
    finish({ kind: "results", items: [view("5", "Previous")] });
    await reading;
    await session.retry();
    expect(native.call).toHaveBeenCalledTimes(2);
    expect(session.items).toEqual([]);
  });

  it("a lost reply times out and cannot supersede the retried search", async () => {
    vi.useFakeTimers();
    const { BookmarksSession } = await import("../lib/bookmarks-session.svelte");
    const session = new BookmarksSession("profile");
    let finish!: (reply: BookmarkResponse) => void;
    native.call
      .mockReturnValueOnce(new Promise<BookmarkResponse>((resolve) => (finish = resolve)))
      .mockResolvedValueOnce({ kind: "results", items: [view("2", "Essay")] });
    const first = session.start("Essay");
    await vi.advanceTimersByTimeAsync(10_000);
    await first;
    expect(session.loading).toBe(false);
    expect(session.error).toBe("unavailable");
    await session.retry();
    expect(native.call).toHaveBeenLastCalledWith("profile", { kind: "search", query: "Essay" });
    finish({ kind: "results", items: [] });
    await vi.advanceTimersByTimeAsync(0);
    expect(session.items.map((row) => row.id)).toEqual(["2"]);
    expect(session.error).toBeNull();
  });

  it("does not accept a listing as confirmation that a bookmark was removed", async () => {
    const { BookmarksSession } = await import("../lib/bookmarks-session.svelte");
    const session = new BookmarksSession("profile");
    native.call.mockResolvedValueOnce(listing(null, []));
    expect(await session.remove("2")).toBe(false);
    expect(session.error).toBe("unavailable");
    expect(native.call).toHaveBeenCalledOnce();
  });

  it("preserves a navigation error instead of refreshing the previous folder", async () => {
    const { BookmarksSession } = await import("../lib/bookmarks-session.svelte");
    const session = new BookmarksSession("profile");
    let destination!: (value: BookmarkResponse) => void;
    native.call.mockResolvedValueOnce(listing("A", []));
    await session.open("A");
    native.call.mockReturnValueOnce(new Promise((resolve) => (destination = resolve)));
    const navigation = session.open("B");
    native.call.mockResolvedValueOnce({ kind: "saved", id: "1" });
    await session.rename("1", "Renamed");
    destination({ kind: "error", error: "unavailable" });
    await navigation;
    expect(session.error).toBe("unavailable");
    expect(native.call).toHaveBeenCalledTimes(3);
  });

  it("refreshes the destination after a write settles during folder navigation", async () => {
    const { BookmarksSession } = await import("../lib/bookmarks-session.svelte");
    const session = new BookmarksSession("profile");
    let finish!: (value: BookmarkResponse) => void;
    let destination!: (value: BookmarkResponse) => void;
    let destinationReads = 0;
    native.call.mockImplementation((_profile: string, call: { kind: string; folder?: string }) => {
      if (call.kind === "rename") return new Promise((resolve) => (finish = resolve));
      if (call.folder === "B" && destinationReads++ === 0)
        return new Promise((resolve) => (destination = resolve));
      return Promise.resolve(
        call.folder === "B" ? listing("B", [], "Fresh") : listing("A", [view("B", "Before")]),
      );
    });
    await session.open("A");
    const write = session.rename("B", "Fresh");
    const navigation = session.open("B");
    finish({ kind: "saved", id: "B" });
    await write;
    expect(
      native.call.mock.calls
        .filter(([, call]) => call.kind === "list")
        .map(([, call]) => call.folder),
    ).toEqual(["A", "B"]);
    destination(listing("B", [], "Before"));
    await navigation;
    expect(session.folder).toBe("B");
    expect(session.path[0]?.title).toBe("Fresh");
    expect(destinationReads).toBe(2);
  });

  it("ignores a prior search reply as soon as the query changes", async () => {
    vi.useFakeTimers();
    const { BookmarksSession } = await import("../lib/bookmarks-session.svelte");
    const session = new BookmarksSession("profile");
    let resolve!: (value: BookmarkResponse) => void;
    native.call.mockReturnValueOnce(new Promise((done) => (resolve = done)));
    session.search("old");
    await vi.advanceTimersByTimeAsync(200);
    session.search("new");
    resolve({ kind: "results", items: [view("1", "Old result")] });
    await vi.advanceTimersByTimeAsync(0);
    expect(session.items).toEqual([]);
    native.call.mockResolvedValueOnce({ kind: "results", items: [view("2", "New result")] });
    await vi.advanceTimersByTimeAsync(200);
    expect(session.items.map((item) => item.id)).toEqual(["2"]);
  });

  it("opens folders and keeps only the newest read", async () => {
    const { BookmarksSession } = await import("../lib/bookmarks-session.svelte");
    const session = new BookmarksSession("profile");
    let slow!: (value: BookmarkResponse) => void;
    native.call
      .mockReturnValueOnce(new Promise((resolve) => (slow = resolve)))
      .mockResolvedValueOnce(listing("7", [view("8", "Inside", "https://in.example/")]));
    const older = session.open(null);
    await session.open("7");
    slow(listing(null, [view("1", "Stale")]));
    await older;
    expect(session.folder).toBe("7");
    expect(session.items.map((item) => item.title)).toEqual(["Inside"]);
    expect(native.call).toHaveBeenLastCalledWith("profile", { kind: "list", folder: "7" });
  });

  it("falls back to the top level when the open folder disappears", async () => {
    const { BookmarksSession } = await import("../lib/bookmarks-session.svelte");
    const session = new BookmarksSession("profile");
    native.call
      .mockResolvedValueOnce({ kind: "error", error: "missing" })
      .mockResolvedValueOnce(listing(null, [view("1", "Top")]));
    await session.open("gone");
    await vi.waitFor(() => expect(session.items.map((item) => item.title)).toEqual(["Top"]));
    expect(session.folder).toBeNull();
    expect(session.error).toBeNull();
  });

  it("reads the view again after a write, and reports a refused one", async () => {
    const { BookmarksSession } = await import("../lib/bookmarks-session.svelte");
    const session = new BookmarksSession("profile");
    native.call.mockResolvedValueOnce(listing(null, []));
    await session.open(null);
    native.call
      .mockResolvedValueOnce({ kind: "saved", id: "4" })
      .mockResolvedValueOnce(listing(null, [view("4", "New folder")]));
    expect(await session.addFolder("New folder")).toBe("4");
    expect(session.highlighted).toBe("4");
    expect(session.items.map((item) => item.id)).toEqual(["4"]);
    native.call.mockResolvedValueOnce({ kind: "error", error: "cycle" });
    expect(await session.move("4", "4", 0)).toBe(false);
    expect(session.error).toBe("cycle");
  });

  it("searches after a pause and returns to the folder when cleared", async () => {
    vi.useFakeTimers();
    const { BookmarksSession } = await import("../lib/bookmarks-session.svelte");
    const session = new BookmarksSession("profile");
    native.call.mockResolvedValue({ kind: "results", items: [view("2", "Docs", "https://d/")] });
    session.search("do");
    session.search("doc");
    await vi.advanceTimersByTimeAsync(200);
    expect(native.call).toHaveBeenCalledOnce();
    expect(native.call).toHaveBeenLastCalledWith("profile", { kind: "search", query: "doc" });
    native.call.mockResolvedValue(listing(null, []));
    session.search("");
    await vi.advanceTimersByTimeAsync(0);
    expect(native.call).toHaveBeenLastCalledWith("profile", { kind: "list", folder: null });
  });

  it("bounds the initial search at a whole UTF-8 character", async () => {
    const { BookmarksSession } = await import("../lib/bookmarks-session.svelte");
    const session = new BookmarksSession("profile");
    native.call.mockResolvedValueOnce({ kind: "results", items: [] });
    const prefix = "界".repeat(170);
    await session.start(prefix + "🌕");
    expect(native.call).toHaveBeenLastCalledWith("profile", { kind: "search", query: prefix });
    session.stop();
  });

  it("starts on a search already in the field", async () => {
    const { BookmarksSession } = await import("../lib/bookmarks-session.svelte");
    const session = new BookmarksSession("profile");
    native.call.mockResolvedValueOnce({
      kind: "results",
      items: [view("1", "Docs", "https://d/")],
    });
    await session.start("do");
    expect(native.call).toHaveBeenCalledExactlyOnceWith("profile", {
      kind: "search",
      query: "do",
    });
    expect(session.items.map((item) => item.id)).toEqual(["1"]);
    native.call.mockResolvedValueOnce(listing(null, [view("2", "Top")]));
    await session.start("  ");
    expect(native.call).toHaveBeenLastCalledWith("profile", { kind: "list", folder: null });
    expect(session.query).toBe("");
  });

  it("falls back to the top level when a revealed bookmark is gone", async () => {
    const { BookmarksSession } = await import("../lib/bookmarks-session.svelte");
    const session = new BookmarksSession("profile");
    native.call
      .mockResolvedValueOnce({ kind: "error", error: "missing" })
      .mockResolvedValueOnce(listing(null, [view("1", "Top")]));
    await session.reveal("9");
    await vi.waitFor(() => expect(session.items.map((item) => item.id)).toEqual(["1"]));
    expect(session.folder).toBeNull();
    expect(session.error).toBeNull();
    expect(session.highlighted).toBeNull();
    expect(native.call).toHaveBeenLastCalledWith("profile", { kind: "list", folder: null });
  });

  it("keeps a long search within the bytes native accepts", async () => {
    vi.useFakeTimers();
    const { BookmarksSession } = await import("../lib/bookmarks-session.svelte");
    const session = new BookmarksSession("profile");
    // Native refuses a query past MAX_QUERY_BYTES (512) UTF-8 bytes, so an
    // over-long one comes back as an error instead of results.
    native.call.mockImplementation((_profile: string, call: { kind: string; query?: string }) =>
      Promise.resolve(
        call.kind === "search" && new TextEncoder().encode(call.query ?? "").length > 512
          ? { kind: "error", error: "invalid" }
          : { kind: "results", items: [] },
      ),
    );
    session.search("é".repeat(600));
    await vi.advanceTimersByTimeAsync(200);
    const sent = (native.call.mock.lastCall?.[1] as { query: string }).query;
    expect(sent).toBe("é".repeat(256));
    expect(new TextEncoder().encode(sent).length).toBeLessThanOrEqual(512);
    // Cutting at a fixed length would leave half an emoji behind.
    session.search("a".repeat(511) + "😀".repeat(3));
    await vi.advanceTimersByTimeAsync(200);
    const clipped = (native.call.mock.lastCall?.[1] as { query: string }).query;
    expect(new TextDecoder().decode(new TextEncoder().encode(clipped))).toBe(clipped);
    expect(session.error).toBeNull();
  });

  it("does not search twice when a write settles during the search pause", async () => {
    vi.useFakeTimers();
    const { BookmarksSession } = await import("../lib/bookmarks-session.svelte");
    const session = new BookmarksSession("profile");
    native.call.mockImplementation((_profile: string, call: { kind: string }) =>
      Promise.resolve<BookmarkResponse>(
        call.kind === "search" ? { kind: "results", items: [] } : { kind: "saved", id: null },
      ),
    );
    session.search("rust");
    // The write's refresh reads the query itself, so the paused search must
    // not send the same query again when its pause ends.
    await session.remove("1");
    await vi.advanceTimersByTimeAsync(200);
    expect(native.call.mock.calls.filter(([, call]) => call.kind === "search")).toEqual([
      ["profile", { kind: "search", query: "rust" }],
    ]);
  });

  it("does not refresh again when the search that lands was made after the write", async () => {
    vi.useFakeTimers();
    const { BookmarksSession } = await import("../lib/bookmarks-session.svelte");
    const session = new BookmarksSession("profile");
    let firstSearch!: (value: BookmarkResponse) => void;
    let finishWrite!: (value: BookmarkResponse) => void;
    native.call.mockReturnValueOnce(new Promise((resolve) => (firstSearch = resolve)));
    session.search("r");
    await vi.advanceTimersByTimeAsync(200);
    // The query changes while the first search is unanswered.
    session.search("ru");
    native.call.mockReturnValueOnce(new Promise((resolve) => (finishWrite = resolve)));
    const write = session.remove("1");
    finishWrite({ kind: "saved", id: null });
    await write;
    // The stale reply lands, then the paused search for "ru" runs.
    firstSearch({ kind: "results", items: [] });
    native.call.mockResolvedValue({ kind: "results", items: [] });
    await vi.advanceTimersByTimeAsync(200);
    await vi.advanceTimersByTimeAsync(0);
    expect(native.call.mock.calls.filter(([, call]) => call.kind === "search")).toEqual([
      ["profile", { kind: "search", query: "r" }],
      ["profile", { kind: "search", query: "ru" }],
    ]);
  });
});
