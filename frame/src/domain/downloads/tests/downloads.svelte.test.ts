import { beforeEach, expect, test, vi } from "vitest";
import type { DownloadCall, DownloadResponse, DownloadView } from "$shared/ipc/bindings";

const host = vi.hoisted(() => ({
  call: vi.fn(),
  listener: null as null | ((event: { payload: { profile: string } }) => void),
}));
vi.mock("$shared/ipc/bindings", async () => {
  const { mockBindings } = await import("$shared/testing/bindings");
  return mockBindings({ downloadCall: host.call });
});
vi.mock("$shared/ipc/native-events", () => ({
  events: {
    downloadsChanged: {
      listen: (listener: typeof host.listener) => {
        host.listener = listener;
        return Promise.resolve(() => {
          host.listener = null;
        });
      },
    },
  },
}));
const profile = "00000000000000000000000001";
const entry: DownloadView = {
  id: "00000000000000000000000002",
  revision: "00000001",
  created_at: "1",
  filename: "fixture.txt",
  source: "https://example.com",
  source_is_context: false,
  state: "receiving",
  received: "10",
  total: "100",
  error: null,
  insecure: false,
};
function deferred() {
  let resolve!: (response: DownloadResponse) => void;
  return {
    promise: new Promise<DownloadResponse>((done) => {
      resolve = done;
    }),
    resolve: (response: DownloadResponse) => resolve(response),
  };
}
beforeEach(() => {
  vi.resetModules();
  host.call.mockReset();
  host.listener = null;
});

test.each([false, true])(
  "loading more reconciles a previously observed download (newer live update: %s)",
  async (liveUpdate) => {
    const first = { ...entry, id: "00000000000000000000000050" };
    const older = { ...entry, id: "00000000000000000000000001" };
    const completed: DownloadView = {
      ...entry,
      revision: "00000002",
      state: "completed",
      received: "100",
    };
    host.call.mockResolvedValueOnce({
      kind: "page",
      entries: [first],
      next: first.id,
      supported: true,
      cleanup: { running: false, error: null },
    });
    const { DownloadSession } = await import("../downloads.svelte");
    const session = new DownloadSession(profile);
    await session.reload();
    host.call.mockResolvedValueOnce({
      kind: "updates",
      entries: [entry],
      removed: [],
      cleanup: { running: false, error: null },
    });
    await session.refresh();

    const page = deferred();
    host.call.mockReturnValueOnce(page.promise);
    const loading = session.reload(true);
    expect(host.call).toHaveBeenLastCalledWith(profile, {
      kind: "list",
      before: first.id,
      limit: 50,
    });
    if (liveUpdate) {
      host.call.mockResolvedValueOnce({
        kind: "updates",
        entries: [completed],
        removed: [],
        cleanup: { running: false, error: null },
      });
      await session.refresh();
    }
    page.resolve({
      kind: "page",
      entries: [liveUpdate ? entry : completed, older],
      next: null,
      supported: true,
      cleanup: { running: false, error: null },
    });
    await loading;
    expect(session.entries).toEqual([first, completed, older]);
    expect(session.next).toBeNull();
    session.stop();
  },
);

test("a lost history reply releases Load more and cannot undo a successful retry", async () => {
  const { DownloadSession } = await import("../downloads.svelte");
  const session = new DownloadSession(profile);
  const old = deferred();
  const older = { ...entry, id: "00000000000000000000000001" };
  const page = {
    kind: "page",
    supported: true,
    entries: [entry],
    next: entry.id,
    cleanup: { running: false, error: null },
  } as const;
  host.call
    .mockResolvedValueOnce(page)
    .mockReturnValueOnce(old.promise)
    .mockResolvedValueOnce({ ...page, entries: [older], next: null });
  vi.useFakeTimers();
  try {
    await session.start();
    const waiting = session.reload(true);
    await vi.advanceTimersByTimeAsync(16_000);
    expect(session.loading).toBe(false);
    await waiting;
    expect(session.error).toBe("unavailable");
    expect(session.entries).toEqual([entry]);
    await session.retry();
    expect(host.call).toHaveBeenLastCalledWith(profile, {
      kind: "list",
      before: entry.id,
      limit: 50,
    });
    old.resolve({ ...page, entries: [] });
    await vi.advanceTimersByTimeAsync(0);
    expect(session.entries).toEqual([entry, older]);
    expect(session.error).toBeNull();
    expect(session.next).toBeNull();
  } finally {
    session.stop();
    old.resolve({ kind: "error", error: "unavailable" });
    vi.useRealTimers();
  }
});

test("a preferences read can time out but the system folder picker stays interactive", async () => {
  const { DownloadSession } = await import("../downloads.svelte");
  const session = new DownloadSession(profile);
  const lost = deferred();
  const dialog = deferred();
  host.call.mockReturnValueOnce(lost.promise).mockReturnValueOnce(dialog.promise);
  vi.useFakeTimers();
  try {
    const read = session.perform({ kind: "preferences" });
    await vi.advanceTimersByTimeAsync(16_000);
    expect(session.busy).toBe(false);
    await read;
    expect(session.error).toBe("unavailable");
    const choosing = session.perform({ kind: "choose_directory" });
    await vi.advanceTimersByTimeAsync(60_000);
    expect(session.busy).toBe(true);
    dialog.resolve({ kind: "error", error: "cancelled" });
    await choosing;
    lost.resolve({
      kind: "preferences",
      preferences: { directory: "/Old", ask_destination: true },
      supported: true,
      site_downloads_require_confirmation: false,
    });
    await vi.advanceTimersByTimeAsync(0);
    expect(session.preferences).toBeNull();
    expect(session.error).toBeNull();
    expect(host.call).toHaveBeenCalledTimes(2);
  } finally {
    session.stop();
    lost.resolve({ kind: "error", error: "unavailable" });
    dialog.resolve({ kind: "error", error: "cancelled" });
    vi.useRealTimers();
  }
});

test.each([
  { kind: "error", error: "cancelled" },
  { kind: "preferences" },
  { kind: "preferences", preferences: { directory: 5, ask_destination: true } },
])("an incomplete or cancelled folder read stays retryable (%j)", async (reply) => {
  const { DownloadSession } = await import("../downloads.svelte");
  const session = new DownloadSession(profile);
  host.call.mockResolvedValueOnce(reply);
  await session.perform({ kind: "preferences" });
  expect(session.preferences).toBeNull();
  expect(session.error).toBe("unavailable");
  expect(session.busy).toBe(false);
});

test("an unrelated reply cannot count as a successful history or folder read", async () => {
  const { DownloadSession } = await import("../downloads.svelte");
  const session = new DownloadSession(profile);
  host.call.mockResolvedValue({ kind: "accepted" });
  await session.reload();
  expect(session.error).toBe("unavailable");
  expect(session.loading).toBe(false);
  await session.perform({ kind: "preferences" });
  expect(session.error).toBe("unavailable");
  expect(session.busy).toBe(false);
});

test("retry keeps the history when a live entry has filled the last slot", async () => {
  const { DownloadSession } = await import("../downloads.svelte");
  const session = new DownloadSession(profile);
  const item = (id: number) => ({ ...entry, id: String(id).padStart(26, "0") });
  const cleanup = { running: false, error: null };
  const page = {
    kind: "page",
    entries: [item(2000)],
    next: item(2000).id,
    supported: true,
    cleanup,
  };
  host.call
    .mockResolvedValueOnce(page)
    .mockResolvedValueOnce({ kind: "error", error: "unavailable" })
    .mockResolvedValueOnce({ kind: "updates", entries: [item(2001)], removed: [], cleanup })
    .mockResolvedValueOnce(page);
  await session.start();
  session.entries = Array.from({ length: 1999 }, (_, at) => item(2000 - at));
  session.next = item(2).id;
  await session.reload(true);
  expect(session.error).toBe("unavailable");
  await session.refresh();
  expect(session.canLoadMore).toBe(false);

  await session.retry();
  expect(host.call).toHaveBeenCalledTimes(3);
  expect(session.error).toBeNull();
  expect(session.entries).toHaveLength(2000);
  expect(session.entries.at(-1)?.id).toBe(item(2).id);
  expect(session.next).toBe(item(2).id);
  session.stop();
});

test("loading an older page cannot exceed the history limit", async () => {
  const { DownloadSession } = await import("../downloads.svelte");
  const session = new DownloadSession(profile);
  const item = (id: number) => ({ ...entry, id: String(id).padStart(26, "0") });
  session.entries = [...Array.from({ length: 1998 }, (_, at) => item(2001 - at)), item(1)];
  session.next = item(4).id;
  host.call.mockResolvedValueOnce({
    kind: "page",
    entries: [item(3), item(2)],
    next: item(2).id,
    supported: true,
    cleanup: { running: false, error: null },
  });

  await session.reload(true);
  expect(session.entries).toHaveLength(2000);
  expect(session.entries.at(-1)?.id).toBe(item(2).id);
  expect(session.entries.some(({ id }) => id === item(1).id)).toBe(false);
  await session.reload(true);
  expect(host.call).toHaveBeenCalledOnce();
});

test("pagination resumes after the oldest retained download when a page was trimmed", async () => {
  const { DownloadSession } = await import("../downloads.svelte");
  const session = new DownloadSession(profile);
  const item = (id: number) => ({ ...entry, id: String(id).padStart(26, "0") });
  session.entries = Array.from({ length: 1999 }, (_, at) => item(2002 - at));
  session.next = item(4).id;
  const cleanup = { running: false, error: null };
  host.call.mockResolvedValueOnce({
    kind: "page",
    entries: [item(3), item(2)],
    next: null,
    supported: true,
    cleanup,
  });
  await session.reload(true);

  host.call.mockResolvedValueOnce({
    kind: "updates",
    entries: [],
    removed: [item(2002).id],
    cleanup,
  });
  await session.refresh();
  host.call.mockResolvedValueOnce({
    kind: "page",
    entries: [item(2)],
    next: null,
    supported: true,
    cleanup,
  });
  await session.reload(true);

  expect(host.call).toHaveBeenLastCalledWith(profile, {
    kind: "list",
    before: item(3).id,
    limit: 50,
  });
  expect(session.entries.at(-1)?.id).toBe(item(2).id);
  expect(session.next).toBeNull();
});

test("a live update that trims history keeps the trimmed downloads reachable", async () => {
  const { DownloadSession } = await import("../downloads.svelte");
  const session = new DownloadSession(profile);
  const item = (id: number) => ({ ...entry, id: String(id).padStart(26, "0") });
  // A full history, with the cursor at its oldest row.
  session.entries = Array.from({ length: 2000 }, (_, at) => item(3000 - at));
  session.next = item(1001).id;
  const cleanup = { running: false, error: null };
  // Two live additions push the two oldest rows out of the list.
  host.call.mockResolvedValueOnce({
    kind: "updates",
    entries: [item(3002), item(3001)],
    removed: [],
    cleanup,
  });
  await session.refresh();
  expect(session.entries).toHaveLength(2000);
  expect(session.entries.at(-1)?.id).toBe(item(1003).id);
  // Once rows are cleared, loading more resumes at the oldest kept row, so the
  // trimmed ones (1002, 1001) are not skipped.
  host.call.mockResolvedValueOnce({
    kind: "updates",
    entries: [],
    removed: [item(3000).id, item(2999).id, item(2998).id],
    cleanup,
  });
  await session.refresh();
  expect(session.canLoadMore).toBe(true);
  host.call.mockResolvedValueOnce({
    kind: "page",
    entries: [],
    next: null,
    supported: true,
    cleanup,
  });
  await session.reload(true);
  expect(host.call).toHaveBeenLastCalledWith(profile, {
    kind: "list",
    before: item(1003).id,
    limit: 50,
  });
  session.stop();
});

test("the status indicator reads a bounded snapshot on subscribe and ignores another profile", async () => {
  host.call.mockResolvedValue({
    kind: "updates",
    cleanup: { running: false, error: null },
    entries: [entry],
    removed: [],
  });
  const { DownloadSession } = await import("../downloads.svelte");
  const session = new DownloadSession(profile);
  await session.start(false);
  expect(host.call).toHaveBeenCalledTimes(1);
  host.listener?.({ payload: { profile: "other" } });
  expect(host.call).toHaveBeenCalledTimes(1);
  host.listener?.({ payload: { profile } });
  await vi.waitFor(() => expect(session.entries).toHaveLength(1));
  expect(host.call).toHaveBeenCalledWith(profile, { kind: "updates" });
  session.stop();
});

test("a late history page cannot roll back newer native progress", async () => {
  const page = deferred();
  host.call.mockImplementation((_profile, call) =>
    call.kind === "list"
      ? page.promise
      : Promise.resolve({
          kind: "updates",
          cleanup: { running: false, error: null },
          entries: [{ ...entry, revision: "00000002", received: "80" }],
          removed: [],
        }),
  );
  const { DownloadSession } = await import("../downloads.svelte");
  const session = new DownloadSession(profile);
  const loading = session.reload();
  await session.refresh();
  page.resolve({
    kind: "page",
    cleanup: { running: false, error: null },
    entries: [entry],
    next: null,
    supported: true,
  });
  await loading;
  expect(session.entries[0]?.received).toBe("80");
});

test("a removal cannot be resurrected by an older in-flight history page", async () => {
  const page = deferred();
  host.call.mockImplementation((_profile, call) =>
    call.kind === "list"
      ? page.promise
      : Promise.resolve({
          kind: "updates",
          cleanup: { running: false, error: null },
          entries: [],
          removed: [entry.id],
        }),
  );
  const { DownloadSession } = await import("../downloads.svelte");
  const session = new DownloadSession(profile);
  const loading = session.reload();
  await session.refresh();
  page.resolve({
    kind: "page",
    cleanup: { running: false, error: null },
    entries: [entry],
    next: null,
    supported: true,
  });
  await loading;
  expect(session.entries).toHaveLength(0);
});

test("a stopped profile ignores an outstanding native response", async () => {
  const page = deferred();
  host.call.mockReturnValue(page.promise);
  const { DownloadSession } = await import("../downloads.svelte");
  const session = new DownloadSession(profile);
  const loading = session.reload();
  session.stop();
  page.resolve({
    kind: "page",
    cleanup: { running: false, error: null },
    entries: [entry],
    next: null,
    supported: true,
  });
  await loading;
  expect(session.entries).toHaveLength(0);
});

test("a download started during a history read survives an older empty page", async () => {
  const page = deferred();
  host.call.mockImplementation((_profile, call) =>
    call.kind === "list"
      ? page.promise
      : Promise.resolve({
          kind: "updates",
          cleanup: { running: false, error: null },
          entries: [entry],
          removed: [],
        }),
  );
  const { DownloadSession } = await import("../downloads.svelte");
  const session = new DownloadSession(profile);
  const loading = session.reload();
  await session.refresh();
  page.resolve({
    kind: "page",
    cleanup: { running: false, error: null },
    entries: [],
    next: null,
    supported: true,
  });
  await loading;
  expect(session.entries).toEqual([entry]);
});

test.each([false, true])(
  "live updates recover after a failed read (transport error: %s)",
  async (transportError) => {
    const { DownloadSession } = await import("../downloads.svelte");
    const session = new DownloadSession(profile);
    if (transportError) host.call.mockRejectedValueOnce(new Error("native call failed"));
    else host.call.mockResolvedValueOnce({ kind: "error", error: "unavailable" });
    await session.refresh();
    expect(session.error).toBe("unavailable");

    host.call.mockResolvedValueOnce({
      kind: "updates",
      entries: [entry],
      removed: [],
      cleanup: { running: false, error: null },
    });
    await session.refresh();
    expect(session.entries).toEqual([entry]);
    expect(session.error).toBeNull();
  },
);

test("retrying a live update failure removes deleted downloads from loaded history", async () => {
  const latest = { ...entry, id: "00000000000000000000000004" };
  const deleted: DownloadView = { ...entry, id: "00000000000000000000000003", state: "completed" };
  const completed: DownloadView = {
    ...entry,
    revision: "00000002",
    state: "completed",
    received: "100",
  };
  const cleanup = { running: false, error: null };
  let older = [deleted, entry];
  let failUpdates = false;
  host.call.mockImplementation(async (_profile: string, call: DownloadCall) => {
    if (call.kind === "list") {
      return {
        kind: "page",
        entries: call.before ? older : [latest],
        next: call.before ? null : latest.id,
        supported: true,
        cleanup,
      };
    }
    if (failUpdates) return { kind: "error", error: "unavailable" };
    return { kind: "updates", entries: [], removed: [], cleanup };
  });
  const { DownloadSession } = await import("../downloads.svelte");
  const session = new DownloadSession(profile);
  await session.start();
  await session.reload(true);

  failUpdates = true;
  older = [completed];
  await session.refresh();
  expect(session.error).toBe("unavailable");
  expect(session.entries).toEqual([latest, deleted, entry]);

  failUpdates = false;
  await session.retry();
  expect(session.entries).toEqual([latest, completed]);
  expect(session.error).toBeNull();
  session.stop();
});

test("stopping downloads discards a recovery queued behind a history read", async () => {
  const cleanup = { running: false, error: null };
  const first = {
    kind: "page",
    entries: [entry],
    next: entry.id,
    supported: true,
    cleanup,
  } as const;
  const pending = deferred();
  host.call.mockResolvedValueOnce(first).mockReturnValueOnce(pending.promise);
  const { DownloadSession } = await import("../downloads.svelte");
  const session = new DownloadSession(profile);
  await session.start();
  const loading = session.reload(true);

  host.call.mockResolvedValueOnce({ kind: "error", error: "unavailable" });
  await session.refresh();
  await session.retry();
  session.stop();
  pending.resolve({ ...first, entries: [], next: null });
  await loading;

  host.call.mockResolvedValueOnce(first);
  await session.start();
  expect(host.call).toHaveBeenCalledTimes(4);
  expect(session.entries).toEqual([entry]);
  session.stop();
});

test("live reads cannot replace or dismiss a failed download action", async () => {
  const { DownloadSession } = await import("../downloads.svelte");
  const session = new DownloadSession(profile);
  host.call.mockResolvedValueOnce({ kind: "error", error: "destination" });
  await session.perform({ kind: "resume", id: entry.id });
  host.call.mockResolvedValueOnce({ kind: "error", error: "unavailable" });
  await session.refresh();
  expect(session.error).toBe("destination");

  host.call.mockResolvedValueOnce({
    kind: "updates",
    entries: [entry],
    removed: [],
    cleanup: { running: false, error: null },
  });
  await session.refresh();
  expect(session.error).toBe("destination");
});

test("cleanup failures remain visible without hiding history and retries request native cleanup", async () => {
  host.call.mockImplementation((_profile, call) =>
    Promise.resolve(
      call.kind === "retry_cleanup"
        ? { kind: "accepted" }
        : {
            kind: "updates",
            entries: [entry],
            removed: [],
            cleanup: { running: false, error: "changed_file" },
          },
    ),
  );
  const { DownloadSession } = await import("../downloads.svelte");
  const session = new DownloadSession(profile);
  await session.start(false);
  expect(session.entries).toEqual([entry]);
  expect(session.cleanup.error).toBe("changed_file");
  await session.perform({ kind: "retry_cleanup" });
  expect(host.call).toHaveBeenCalledWith(profile, { kind: "retry_cleanup" });
  session.stop();
});

test("late history cannot erase a newer cleanup failure", async () => {
  const page = deferred();
  host.call.mockImplementation((_profile, call) =>
    call.kind === "list"
      ? page.promise
      : Promise.resolve({
          kind: "updates",
          entries: [],
          removed: [],
          cleanup: { running: false, error: "destination" },
        }),
  );
  const { DownloadSession } = await import("../downloads.svelte");
  const session = new DownloadSession(profile);
  const loading = session.reload();
  await session.refresh();
  page.resolve({
    kind: "page",
    entries: [],
    next: null,
    supported: true,
    cleanup: { running: false, error: null },
  });
  await loading;
  expect(session.cleanup.error).toBe("destination");
});

/** A device whose locale collation reorders ids, as some real ones do. */
function deviceCollation(locale: string) {
  const collator = new Intl.Collator(locale);
  vi.spyOn(String.prototype, "localeCompare").mockImplementation(function (
    this: string,
    that: string,
  ) {
    return collator.compare(this, that);
  });
}

test("the history stays newest first on a device whose collation reorders ids", async () => {
  // Lithuanian collation puts Y before J, while the native store orders a
  // ULID by code unit (J before Y).
  deviceCollation("lt");
  const older = { ...entry, id: `01J${"0".repeat(23)}` };
  const newer = { ...entry, id: `01Y${"0".repeat(23)}` };
  host.call.mockResolvedValueOnce({
    kind: "updates",
    entries: [older, newer],
    removed: [],
    cleanup: { running: false, error: null },
  });
  const { DownloadSession } = await import("../downloads.svelte");
  const session = new DownloadSession(profile);
  await session.refresh();
  expect(session.entries.map((e) => e.id)).toEqual([newer.id, older.id]);
  session.stop();
});

test("a trimmed history keeps its cursor below every retained row", async () => {
  // Under Lithuanian collation J sorts above Y, the reverse of the native
  // store's code-unit order. A page trimmed inside the page must still resume
  // at the retained boundary, or the rows below it can never be loaded again.
  deviceCollation("lt");
  const { DownloadSession } = await import("../downloads.svelte");
  const session = new DownloadSession(profile);
  const id = (head: string, n: number) => `${head}${String(n).padStart(25, "0")}`;
  session.entries = Array.from({ length: 1999 }, (_, at) => ({ ...entry, id: id("Z", 1999 - at) }));
  session.next = id("Z", 0);
  // A full page runs from Y down to J, so the native cursor is J. Under the
  // collation the J rows sort above Y, so the trim keeps a J row and leaves Y
  // above the cursor.
  const page = [
    { ...entry, id: id("Y", 0) },
    ...Array.from({ length: 49 }, (_, at) => ({ ...entry, id: id("J", 49 - at) })),
  ];
  host.call.mockResolvedValueOnce({
    kind: "page",
    entries: page,
    next: page.at(-1)!.id,
    supported: true,
    cleanup: { running: false, error: null },
  });
  await session.reload(true);
  expect(session.entries).toHaveLength(2000);
  // The cursor is exclusive: every row above it must already be loaded, or
  // the trimmed rows between them can never be reached again.
  const loaded = new Set(session.entries.map((row) => row.id));
  for (const row of page) {
    if (row.id > session.next!) expect(loaded.has(row.id)).toBe(true);
  }
  session.stop();
});
