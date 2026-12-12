import { afterEach, expect, test, vi } from "vitest";
import { MediaLibrary } from "../media-library.svelte";
import { MAX_LISTED } from "../resource-model";

const call = vi.hoisted(() => vi.fn());
vi.mock("$shared/ipc/bindings", async () => {
  const { mockBindings } = await import("$shared/testing/bindings");
  return mockBindings({ resourceCall: call });
});

const profile = "00000000000000000000000001";

function page(start: number, next: string | null) {
  const items = Array.from({ length: 100 }, (_, index) => ({
    id: String(start + index),
    title: "image.png",
  }));
  return { profile, response: { kind: "page", items, next } };
}

afterEach(() => {
  call.mockReset();
  vi.useRealTimers();
});

test("refreshing two pages follows the new cursor and keeps the previous rows on failure", async () => {
  const library = new MediaLibrary(profile);
  call.mockResolvedValueOnce(page(0, "a")).mockResolvedValueOnce(page(100, "b"));
  await library.reload();
  await library.more();
  const original = library.items;
  call.mockResolvedValueOnce(page(1, "c")).mockRejectedValueOnce(new Error("offline"));
  await library.reload();
  expect(library.failure).toBe("refresh");
  expect(library.items).toBe(original);
  expect(library.next).toBe("b");
  call.mockResolvedValueOnce(page(1, "d")).mockResolvedValueOnce(page(101, null));
  await library.reload();
  expect(call.mock.calls.map(([, request]) => request.query.after)).toEqual([
    null,
    "a",
    null,
    "c",
    null,
    "d",
  ]);
  expect(library.items).toHaveLength(200);
  expect(library.items.at(-1)?.id).toBe("200");
  expect(library.next).toBeNull();
  expect(library.failure).toBeNull();
});

test("the library stops at the listing limit and a search starts at the beginning", async () => {
  vi.useFakeTimers();
  const library = new MediaLibrary(profile);
  let start = 0;
  call.mockImplementation(() => {
    const current = start;
    start += 100;
    return page(current, String(start));
  });
  await library.reload();
  for (let i = 0; i < MAX_LISTED / 100 + 1; i++) await library.more();
  expect(library.items).toHaveLength(MAX_LISTED);
  expect(library.full).toBe(true);
  expect(call).toHaveBeenCalledTimes(MAX_LISTED / 100);
  call.mockClear();
  const first = library.search("a");
  const second = library.search("agenda");
  await vi.advanceTimersByTimeAsync(200);
  await Promise.all([first, second]);
  expect(call).toHaveBeenCalledOnce();
  expect(call.mock.calls[0]![1].query).toMatchObject({ after: null, search: "agenda" });
  expect(library.full).toBe(false);
  expect(library.items).toHaveLength(100);
});

test("a repeated cursor is a failed read and does not replace the visible page", async () => {
  const library = new MediaLibrary(profile);
  call.mockResolvedValueOnce(page(0, "a")).mockResolvedValueOnce(page(100, "a"));
  await library.reload();
  const visible = library.items;
  await library.more();
  expect(library.failure).toBe("more");
  expect(library.loading).toBe(false);
  expect(library.items).toBe(visible);
  expect(library.next).toBe("a");
});

test("disposing during search cancels the delayed read", async () => {
  vi.useFakeTimers();
  const library = new MediaLibrary(profile);
  const pending = library.search("budget");
  library.dispose();
  await vi.advanceTimersByTimeAsync(500);
  await pending;
  expect(call).not.toHaveBeenCalled();
});
