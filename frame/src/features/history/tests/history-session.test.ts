import { afterEach, beforeEach, expect, test, vi } from "vitest";
import type { HistoryResponse, HistoryVisitView } from "$shared/ipc/bindings";
import { HistorySession, historySession } from "../lib/history-session.svelte";

const native = vi.hoisted(() => ({ call: vi.fn() }));
vi.mock("$shared/ipc/bindings", async () => {
  const { mockBindings } = await import("$shared/testing/bindings");
  return mockBindings({ historyCall: native.call });
});

beforeEach(() => vi.resetAllMocks());
afterEach(() => vi.useRealTimers());

const recent: HistoryVisitView = {
  id: "8",
  url: "https://recent.example/",
  title: "Recent",
  visited_at: "8",
  icon: null,
};
const older = { ...recent, id: "3", title: "Older" };
const firstPage = { kind: "page", visits: [recent], next: "8" } satisfies HistoryResponse;

test.each([
  "refused",
  "transport",
  "unexpected",
  "timeout",
  "repeated cursor",
  "empty continuation",
])("only an explicit retry can resume pagination after a failure (%s)", async (reason) => {
  vi.useFakeTimers();
  native.call.mockResolvedValue(firstPage);
  const session = new HistorySession("profile");
  await session.start("sample");
  let late!: (response: HistoryResponse) => void;
  if (reason === "timeout") native.call.mockReturnValueOnce(new Promise((done) => (late = done)));
  else if (reason === "transport") native.call.mockRejectedValueOnce(new Error("offline"));
  else if (reason === "repeated cursor") native.call.mockResolvedValueOnce(firstPage);
  else if (reason === "empty continuation")
    native.call.mockResolvedValueOnce({ kind: "page", visits: [], next: "4" });
  else
    native.call.mockResolvedValueOnce(
      reason === "refused"
        ? { kind: "error", error: "capacity" }
        : { kind: "closed_tabs", tabs: [] },
    );
  const pending = session.reload(true);
  await vi.advanceTimersByTimeAsync(8000);
  await pending;
  await session.reload(true);
  expect(native.call).toHaveBeenCalledTimes(2);
  expect(session.visits).toEqual([recent]);
  expect(session.error).toBeNull();

  native.call.mockResolvedValueOnce({ kind: "page", visits: [older], next: null });
  session.retry();
  session.retry();
  await vi.advanceTimersByTimeAsync(0);
  late?.(firstPage);
  await vi.advanceTimersByTimeAsync(0);
  expect(native.call).toHaveBeenCalledTimes(3);
  expect(native.call.mock.calls[2]).toEqual(native.call.mock.calls[1]);
  expect(native.call.mock.calls[2]?.[1]).toMatchObject({ query: "sample", before: "8" });
  expect(session.visits).toEqual([recent, older]);
  expect(session.exhausted).toBe(true);
  session.stop();
});

test("a failed continuation does not follow a new filter or a new visit", async () => {
  vi.useFakeTimers();
  const session = new HistorySession("profile");
  native.call
    .mockResolvedValue(firstPage)
    .mockResolvedValueOnce(firstPage)
    .mockRejectedValueOnce(new Error("offline"));
  await session.start();
  await session.reload(true);
  session.search("edited");
  session.retry();
  expect(native.call).toHaveBeenCalledTimes(2);
  await vi.advanceTimersByTimeAsync(180);
  expect(native.call.mock.calls[2]?.[1]).toMatchObject({ query: "edited", before: null });

  native.call.mockRejectedValueOnce(new Error("offline"));
  await session.reload(true);
  session.stop();
  await session.start();
  native.call.mockResolvedValueOnce({ kind: "page", visits: [older], next: null });
  await session.reload(true);
  expect(session.visits).toEqual([recent, older]);
  session.stop();
});

test("a new search cannot paginate with the previous query's cursor", async () => {
  vi.useFakeTimers();
  const visit: HistoryVisitView = {
    id: "1",
    url: "https://old.example/",
    title: "Old",
    visited_at: "1",
    icon: null,
  };
  native.call.mockResolvedValueOnce({ kind: "page", visits: [visit], next: "1" });
  const session = new HistorySession("profile");
  await session.start("old");
  session.search("new");
  native.call.mockResolvedValueOnce({ kind: "page", visits: [], next: null });
  await session.reload(true);
  expect(native.call).toHaveBeenCalledTimes(1);
  await vi.advanceTimersByTimeAsync(180);
  expect(native.call).toHaveBeenLastCalledWith(
    "profile",
    expect.objectContaining({ kind: "page", query: "new", before: null }),
  );
  expect(session.visits).toEqual([]);
  session.stop();
});

test.each(["page", "error"])(
  "a prior query's %s reply is ignored during debounce",
  async (kind) => {
    vi.useFakeTimers();
    const oldVisit: HistoryVisitView = {
      id: "1",
      url: "https://old.example/",
      title: "Old",
      visited_at: "1",
      icon: null,
    };
    let finish!: (response: HistoryResponse) => void;
    native.call.mockReturnValueOnce(new Promise((resolve) => (finish = resolve)));
    const session = new HistorySession("profile");
    const pending = session.start("old");
    session.search("new");
    finish(
      kind === "page"
        ? { kind: "page", visits: [oldVisit], next: "1" }
        : { kind: "error", error: "unavailable" },
    );
    await pending;
    expect(session.visits).toEqual([]);
    expect(session.error).toBeNull();
    expect(session.exhausted).toBe(true);
    const next = { ...oldVisit, id: "2", title: "New", url: "https://new.example/" };
    native.call.mockResolvedValueOnce({ kind: "page", visits: [next], next: null });
    await vi.advanceTimersByTimeAsync(180);
    expect(native.call).toHaveBeenLastCalledWith(
      "profile",
      expect.objectContaining({ kind: "page", query: "new", before: null }),
    );
    expect(session.visits).toEqual([next]);
    expect(session.loading).toBe(false);
    session.stop();
  },
);

test("changing the range runs the pending search only once", async () => {
  vi.useFakeTimers();
  native.call.mockResolvedValue({ kind: "page", visits: [], next: null });
  const session = new HistorySession("profile");
  await session.start();

  session.search("rust");
  session.scope("week");
  expect(native.call).toHaveBeenLastCalledWith("profile", {
    kind: "page",
    query: "rust",
    range: "week",
    before: null,
    limit: 100,
  });

  await vi.advanceTimersByTimeAsync(180);
  expect(native.call).toHaveBeenCalledTimes(2);
  session.stop();
});

test("a listing begun before Forget cannot bring deleted visits back", async () => {
  const visit: HistoryVisitView = {
    id: "1",
    url: "https://example.com/",
    title: "Example",
    visited_at: "1",
    icon: null,
  };
  let resolve!: (response: HistoryResponse) => void;
  native.call.mockReturnValueOnce(new Promise((done) => (resolve = done)));
  const session = new HistorySession("profile");
  const listing = session.start();
  const kept = { ...visit, id: "2", url: "https://kept.example/" };
  native.call
    .mockResolvedValueOnce({ kind: "removed", count: 1 })
    .mockResolvedValueOnce({ kind: "page", visits: [kept], next: "2" });
  await session.forget([visit.url]);
  resolve({ kind: "page", visits: [visit], next: null });
  await listing;
  expect(session.visits).toEqual([kept]);
  expect(session.exhausted).toBe(false);
  expect(session.loading).toBe(false);
  session.stop();
});

test("stopping the session while Forget is pending does not start another listing", async () => {
  native.call.mockResolvedValueOnce({ kind: "page", visits: [], next: null });
  const session = new HistorySession("profile");
  await session.start();
  native.call.mockReturnValueOnce(new Promise(() => {}));
  const forgetting = session.forget(["https://example.com/"]);
  session.stop();
  await forgetting;
  expect(native.call).toHaveBeenCalledTimes(2);
  expect(session.error).toBeNull();
});

test.each(["forget", "clear"] as const)(
  "closing during %s leaves the cached session usable",
  async (kind) => {
    const host = `closing-${kind}`;
    const session = historySession("profile", host);
    native.call.mockResolvedValueOnce({ kind: "page", visits: [], next: null });
    await session.start();
    native.call.mockReturnValueOnce(new Promise(() => {}));
    const pending = kind === "forget" ? session.forget(["https://example.com/"]) : session.clear();
    expect(session.busy).toBe(true);
    session.stop();
    await pending;
    expect(session.busy).toBe(false);
    expect(session.error).toBeNull();
    expect(historySession("profile", host)).toBe(session);
    native.call.mockResolvedValueOnce({ kind: "page", visits: [], next: null });
    await session.start();
    const previousCalls = native.call.mock.calls.length;
    native.call
      .mockResolvedValueOnce({ kind: "removed", count: 1 })
      .mockResolvedValueOnce({ kind: "page", visits: [], next: null });
    await session.clear();
    expect(native.call.mock.calls.slice(previousCalls).map(([, call]) => call.kind)).toEqual([
      "clear",
      "page",
    ]);
    expect(session.busy).toBe(false);
    expect(session.error).toBeNull();
    session.stop();
  },
);

test("a multibyte search is cut to the byte bound the IPC accepts", async () => {
  vi.useFakeTimers();
  native.call.mockResolvedValue({ kind: "page", visits: [], next: null });
  const session = new HistorySession("profile");
  const sent = () => native.call.mock.lastCall?.[1];

  // 300 emoji are 300 UTF-16 units but 1200 UTF-8 bytes: a unit slice would
  // keep all of them and the IPC would refuse the query.
  await session.start("😀".repeat(300));
  expect(sent()).toMatchObject({ kind: "page", query: "😀".repeat(128) });

  session.search("漢".repeat(300));
  await vi.advanceTimersByTimeAsync(180);
  expect(sent()).toMatchObject({ kind: "page", query: "漢".repeat(170) });

  // Short ASCII stays whole; long ASCII is cut at the same bound.
  session.search("a".repeat(600));
  await vi.advanceTimersByTimeAsync(180);
  expect(sent()).toMatchObject({ kind: "page", query: "a".repeat(512) });
  session.stop();
});
