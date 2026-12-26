import { expect, test, vi } from "vitest";
import { page } from "vitest/browser";
import { render } from "vitest-browser-svelte";
import type {
  DownloadCall,
  DownloadError,
  DownloadResponse,
  DownloadView,
} from "$shared/ipc/bindings";
import DownloadsList from "../components/DownloadsList.svelte";

const native = vi.hoisted(() => ({
  call: vi.fn(),
  listener: null as null | ((event: { payload: { profile: string } }) => void),
}));

test("resuming after a pause starts a fresh time-left estimate", async () => {
  const profile = "00000000000000000000000009";
  let time = 0;
  vi.spyOn(performance, "now").mockImplementation(() => time);
  let entry: DownloadView = {
    id: "00000000000000000000000008",
    revision: "00000001",
    created_at: "1",
    filename: "resume.zip",
    source: "https://example.com/",
    state: "receiving",
    received: "0",
    total: "10000",
    error: null,
    insecure: false,
  };
  native.call.mockImplementation(async (_profile: string, call: DownloadCall) => ({
    kind: call.kind === "list" ? "page" : "updates",
    entries: [entry],
    next: null,
    removed: [],
    supported: true,
    cleanup: { running: false, error: null },
  }));
  const screen = await render(DownloadsList, { profile });
  await expect.poll(() => screen.container.textContent).toContain("0 B of");
  time = 1000;
  entry = { ...entry, revision: "00000002", received: "1000" };
  native.listener?.({ payload: { profile } });
  await expect.poll(() => screen.container.textContent).toContain("9 sec left");
  entry = { ...entry, revision: "00000003", state: "paused" };
  native.listener?.({ payload: { profile } });
  await expect.poll(() => screen.container.textContent).not.toContain("left");
  time = 601_000;
  entry = { ...entry, revision: "00000004", state: "receiving" };
  native.listener?.({ payload: { profile } });
  await expect.poll(() => screen.container.textContent).toContain("1,000 B of");
  expect(screen.container.textContent).not.toContain("left");
  time = 602_000;
  entry = { ...entry, revision: "00000005", received: "2000" };
  native.listener?.({ payload: { profile } });
  await expect.poll(() => screen.container.textContent).toContain("8 sec left");
  time = 603_000;
  entry = { ...entry, revision: "00000006", received: "10000" };
  native.listener?.({ payload: { profile } });
  await expect.element(screen.getByText("9.8 KB of 9.8 KB", { exact: true })).toBeVisible();
  await expect.element(screen.getByRole("button", { name: "Cancel", exact: true })).toBeVisible();
  await screen.unmount();
});
vi.mock("$shared/ipc/bindings", async () => {
  const { mockBindings } = await import("$shared/testing/bindings");
  return mockBindings({ downloadCall: native.call });
});
vi.mock("$shared/ipc/native-events", () => ({
  events: {
    downloadsChanged: {
      listen: (listener: typeof native.listener) => {
        native.listener = listener;
        return Promise.resolve(() => {
          native.listener = null;
        });
      },
    },
  },
}));

test("retrying a live error while loading more reconciles the loaded history", async () => {
  const profile = "00000000000000000000000001";
  const cleanup = { running: false, error: null };
  const history: DownloadView = {
    id: "00000000000000000000000002",
    revision: "00000001",
    created_at: "1",
    filename: "older.zip",
    source: "https://example.com",
    source_is_context: false,
    state: "completed",
    received: "100",
    total: "100",
    error: null,
    insecure: false,
  };
  const latest = { ...history, id: "00000000000000000000000003", filename: "latest.zip" };
  const olderPage: DownloadResponse = {
    kind: "page",
    entries: [history],
    next: null,
    supported: true,
    cleanup,
  };
  let finishPage!: (response: DownloadResponse) => void;
  const loadingPage = new Promise<DownloadResponse>((resolve) => {
    finishPage = resolve;
  });
  let firstOlderPage = true;
  let failUpdates = true;
  native.call.mockImplementation(async (_profile: string, call: DownloadCall) => {
    if (call.kind === "list") {
      if (!call.before)
        return { kind: "page", entries: [latest], next: latest.id, supported: true, cleanup };
      if (!firstOlderPage) return olderPage;
      firstOlderPage = false;
      return loadingPage;
    }
    if (failUpdates) throw new Error("native call failed");
    return { kind: "updates", entries: [], removed: [], cleanup };
  });
  const screen = await render(DownloadsList, { profile });
  await screen.getByRole("button", { name: "Load more", exact: true }).click();

  native.listener?.({ payload: { profile } });
  await expect
    .element(screen.getByRole("alert"))
    .toHaveTextContent("Downloads are temporarily unavailable.");
  failUpdates = false;
  await screen.getByRole("button", { name: "Try again", exact: true }).click();
  finishPage(olderPage);

  await expect.element(screen.getByRole("alert")).not.toBeInTheDocument();
  expect(native.call).toHaveBeenLastCalledWith(profile, { kind: "updates" });
  await expect.element(screen.getByText(history.filename, { exact: true })).toBeVisible();
  await screen.unmount();
});

test("native completion replaces cancellation with ID-scoped open and reveal actions", async () => {
  const profile = "00000000000000000000000001";
  let entry: DownloadView = {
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
  native.call.mockImplementation(async (_profile: string, call: DownloadCall) => {
    if (call.kind === "list")
      return {
        kind: "page",
        cleanup: { running: false, error: null },
        entries: [entry],
        next: null,
        supported: true,
      };
    if (call.kind === "updates")
      return {
        kind: "updates",
        cleanup: { running: false, error: null },
        entries: [entry],
        removed: [],
      };
    return { kind: "applied" };
  });
  const screen = await render(DownloadsList, { profile });
  await expect.element(page.getByRole("button", { name: "Cancel", exact: true })).toBeVisible();
  await expect.element(page.getByText("10 B of 100 B", { exact: true })).toBeVisible();
  await expect
    .element(page.getByRole("button", { name: "Open fixture.txt", exact: true }))
    .not.toBeInTheDocument();
  entry = { ...entry, revision: "00000002", state: "cancelling" };
  native.listener?.({ payload: { profile } });
  await expect.element(page.getByText("Cancelling… · example.com", { exact: true })).toBeVisible();
  await expect
    .element(page.getByRole("button", { name: "Cancel", exact: true }))
    .not.toBeInTheDocument();
  await expect
    .element(page.getByRole("button", { name: "Remove from list", exact: true }))
    .not.toBeInTheDocument();
  entry = { ...entry, revision: "00000003", state: "completed", received: "100" };
  native.listener?.({ payload: { profile } });
  const open = page.getByRole("button", { name: "Open fixture.txt", exact: true });
  await expect.element(open).toBeVisible();
  await expect
    .element(page.getByRole("button", { name: "Show in folder", exact: true }))
    .toBeInTheDocument();
  await expect
    .element(page.getByRole("button", { name: "Cancel", exact: true }))
    .not.toBeInTheDocument();
  await open.click();
  expect(native.call).toHaveBeenCalledWith(profile, { kind: "open", id: entry.id });
  await screen.unmount();
  expect(native.listener).toBeNull();
});

test("a folder the system refused says so once and offers another folder", async () => {
  const profile = "00000000000000000000000001";
  const entry: DownloadView = {
    id: "00000000000000000000000003",
    revision: "00000004",
    created_at: "1",
    filename: "Terax_0.8.6_aarch64.dmg",
    source: "https://terax.app",
    source_is_context: false,
    state: "failed",
    received: "0",
    total: null,
    error: "permission",
    insecure: false,
  };
  native.call.mockImplementation(async (_profile: string, call: DownloadCall) => {
    if (call.kind === "list")
      return {
        kind: "page",
        cleanup: { running: false, error: null },
        entries: [entry],
        next: null,
        supported: true,
      };
    if (call.kind === "updates")
      return {
        kind: "updates",
        cleanup: { running: false, error: null },
        entries: [],
        removed: [],
      };
    return { kind: "applied" };
  });
  const screen = await render(DownloadsList, { profile });
  await expect.element(page.getByText("No access to this folder", { exact: true })).toBeVisible();
  await page.getByRole("button", { name: "Change Folder", exact: true }).click();
  expect(native.call).toHaveBeenCalledWith(profile, { kind: "choose_directory" });
  await page.getByRole("button", { name: "Clear finished downloads", exact: true }).click();
  expect(native.call).toHaveBeenCalledWith(profile, { kind: "clear" });
  await screen.unmount();
});

test.each<[DownloadError, string]>([
  ["file_busy", "The destination is busy"],
  ["authentication", "The website denied access"],
  ["certificate", "The secure connection could not be verified"],
  ["server", "The website could not provide the file"],
  ["runtime", "The browser process stopped"],
  ["source", "The download source could not be read"],
])(
  "%s failures retain their cause instead of claiming a lost connection",
  async (error, reason) => {
    const entry: DownloadView = {
      id: "00000000000000000000000004",
      revision: "00000001",
      created_at: "1",
      filename: "fixture.txt",
      source: "https://example.com",
      source_is_context: false,
      state: "failed",
      received: "10",
      total: "100",
      error,
      insecure: false,
    };
    native.call.mockImplementation(async (_profile: string, call: DownloadCall) =>
      call.kind === "list"
        ? {
            kind: "page",
            cleanup: { running: false, error: null },
            entries: [entry],
            next: null,
            supported: true,
          }
        : {
            kind: "updates",
            cleanup: { running: false, error: null },
            entries: [entry],
            removed: [],
          },
    );
    const screen = await render(DownloadsList, { profile: "00000000000000000000000001" });
    await expect.element(page.getByText(reason, { exact: true })).toBeVisible();
    await expect
      .element(page.getByText("The connection was lost", { exact: true }))
      .not.toBeInTheDocument();
    await expect
      .element(page.getByRole("button", { name: "Retry Download", exact: true }))
      .not.toBeInTheDocument();
    await screen.unmount();
  },
);

test("retry resumes a retained interrupted transfer by ID and keeps cancellation available", async () => {
  const profile = "00000000000000000000000001";
  let entry: DownloadView = {
    id: "00000000000000000000000005",
    revision: "00000001",
    created_at: "1",
    filename: "fixture.txt",
    source: "https://example.com",
    source_is_context: false,
    state: "paused",
    received: "10",
    total: "100",
    error: "connection_lost",
    insecure: false,
  };
  native.call.mockImplementation(async (_profile: string, call: DownloadCall) => {
    if (call.kind === "resume") {
      entry = { ...entry, revision: "00000002", state: "receiving", error: null };
      return { kind: "accepted" };
    }
    if (call.kind === "list")
      return {
        kind: "page",
        cleanup: { running: false, error: null },
        entries: [entry],
        next: null,
        supported: true,
      };
    return {
      kind: "updates",
      cleanup: { running: false, error: null },
      entries: [entry],
      removed: [],
    };
  });
  const screen = await render(DownloadsList, { profile });
  await expect.element(page.getByText("The connection was lost", { exact: true })).toBeVisible();
  await expect.element(page.getByRole("button", { name: "Cancel", exact: true })).toBeVisible();
  await expect
    .element(page.getByRole("button", { name: "Remove from list", exact: true }))
    .not.toBeInTheDocument();
  await page.getByRole("button", { name: "Retry Download", exact: true }).click();
  expect(native.call).toHaveBeenCalledWith(profile, { kind: "resume", id: entry.id });
  await expect.element(page.getByText("10 B of 100 B", { exact: true })).toBeVisible();
  await expect
    .element(page.getByRole("button", { name: "Retry Download", exact: true }))
    .not.toBeInTheDocument();
  await screen.unmount();
});

test("a resumable short response explains retry without presenting a finished corrupt file", async () => {
  const entry: DownloadView = {
    id: "00000000000000000000000006",
    revision: "00000001",
    created_at: "1",
    filename: "fixture.txt",
    source: "https://example.com",
    source_is_context: false,
    state: "paused",
    received: "10",
    total: "100",
    error: "integrity",
    insecure: false,
  };
  native.call.mockImplementation(async (_profile: string, call: DownloadCall) =>
    call.kind === "list"
      ? {
          kind: "page",
          cleanup: { running: false, error: null },
          entries: [entry],
          next: null,
          supported: true,
        }
      : {
          kind: "updates",
          cleanup: { running: false, error: null },
          entries: [entry],
          removed: [],
        },
  );
  const screen = await render(DownloadsList, { profile: "00000000000000000000000001" });
  await expect.element(page.getByText("The response ended early", { exact: true })).toBeVisible();
  await expect
    .element(page.getByText("The file was incomplete", { exact: true }))
    .not.toBeInTheDocument();
  await expect
    .element(page.getByRole("button", { name: "Retry Download", exact: true }))
    .toBeVisible();
  await expect
    .element(page.getByText("The response ended early", { exact: true }))
    .toHaveAttribute(
      "title",
      "Retry Download can resume this interrupted transfer for up to five minutes while its tab stays open.",
    );
  await screen.unmount();
});

function serving(initial: DownloadView, onCall: (call: DownloadCall) => DownloadView | null) {
  let entry = initial;
  native.call.mockClear();
  native.call.mockImplementation(async (_profile: string, call: DownloadCall) => {
    if (call.kind === "list")
      return {
        kind: "page",
        cleanup: { running: false, error: null },
        entries: [entry],
        next: null,
        supported: true,
      };
    if (call.kind === "updates")
      return {
        kind: "updates",
        cleanup: { running: false, error: null },
        entries: [entry],
        removed: [],
      };
    const next = onCall(call);
    if (next) entry = next;
    return { kind: "accepted" };
  });
}

const base: DownloadView = {
  id: "00000000000000000000000007",
  revision: "00000001",
  created_at: "1",
  filename: "setup.exe",
  source: "https://example.com",
  source_is_context: false,
  state: "receiving",
  received: "10",
  total: "100",
  error: null,
  insecure: false,
};

test("retrying a failed older page keeps the loaded downloads and the cursor", async () => {
  const profile = "00000000000000000000000001";
  const first = { ...base, filename: "recent.zip" };
  const middle = { ...base, id: "00000000000000000000000006", filename: "middle.zip" };
  const last = { ...base, id: "00000000000000000000000005", filename: "old.zip" };
  const pageOf = (item: DownloadView, next: string | null) => ({
    kind: "page",
    entries: [item],
    next,
    supported: true,
    cleanup: { running: false, error: null },
  });
  native.call
    .mockReset()
    .mockResolvedValueOnce(pageOf(first, first.id))
    .mockResolvedValueOnce(pageOf(middle, middle.id))
    .mockRejectedValueOnce(new Error("download history unavailable"))
    .mockResolvedValueOnce(pageOf(last, null));
  const screen = await render(DownloadsList, { profile });
  const more = screen.getByRole("button", { name: "Load more" });
  await more.click();
  await expect.element(screen.getByText(middle.filename, { exact: true })).toBeVisible();
  await more.click();
  await screen.getByRole("button", { name: "Try again" }).click();
  await expect.element(screen.getByText(last.filename, { exact: true })).toBeVisible();
  expect(native.call).toHaveBeenLastCalledWith(profile, {
    kind: "list",
    before: middle.id,
    limit: 50,
  });
  await expect.element(screen.getByText(first.filename, { exact: true })).toBeVisible();
  await expect.element(screen.getByText(middle.filename, { exact: true })).toBeVisible();
  await expect.element(screen.getByRole("alert")).not.toBeInTheDocument();
  await screen.unmount();
});

test("a receiving download can be paused and then resumed, and a pause is not shown as a problem", async () => {
  const profile = "00000000000000000000000001";
  serving({ ...base, filename: "movie.mp4" }, (call) =>
    call.kind === "pause"
      ? { ...base, filename: "movie.mp4", revision: "00000002", state: "paused" }
      : call.kind === "resume"
        ? { ...base, filename: "movie.mp4", revision: "00000003" }
        : null,
  );
  const screen = await render(DownloadsList, { profile });

  await page.getByRole("button", { name: "Pause", exact: true }).click();
  expect(native.call).toHaveBeenCalledWith(profile, { kind: "pause", id: base.id });
  await expect.element(page.getByText("Paused", { exact: true })).toBeVisible();
  // Nobody interrupted it, so it does not offer a retry or read as an error.
  await expect
    .element(page.getByRole("button", { name: "Retry Download", exact: true }))
    .not.toBeInTheDocument();
  await expect.element(page.getByRole("button", { name: "Cancel", exact: true })).toBeVisible();

  await page.getByRole("button", { name: "Resume", exact: true }).click();
  expect(native.call).toHaveBeenCalledWith(profile, { kind: "resume", id: base.id });
  await expect.element(page.getByRole("button", { name: "Pause", exact: true })).toBeVisible();
  await screen.unmount();
});

test("a download of a risky type asks before it is kept and can be deleted instead", async () => {
  const profile = "00000000000000000000000001";
  serving({ ...base, revision: "00000002", state: "held", received: "100" }, (call) =>
    call.kind === "keep"
      ? { ...base, revision: "00000003", state: "completed", received: "100" }
      : call.kind === "discard"
        ? { ...base, revision: "00000003", state: "cancelled" }
        : null,
  );
  const screen = await render(DownloadsList, { profile });

  await expect
    .element(page.getByText("This type of file can harm your computer. Keep it?"))
    .toBeVisible();
  // Held is not finished: it cannot be opened or forgotten before a decision.
  await expect
    .element(page.getByRole("button", { name: "Open setup.exe", exact: true }))
    .not.toBeInTheDocument();
  await expect
    .element(page.getByRole("button", { name: "Remove from list", exact: true }))
    .not.toBeInTheDocument();

  await page.getByRole("button", { name: "Keep", exact: true }).click();
  expect(native.call).toHaveBeenCalledWith(profile, { kind: "keep", id: base.id });
  await expect
    .element(page.getByRole("button", { name: "Open setup.exe", exact: true }))
    .toBeVisible();
  await screen.unmount();
});

test("deleting a held download sends the discard and no keep", async () => {
  const profile = "00000000000000000000000001";
  serving({ ...base, revision: "00000002", state: "held", received: "100" }, (call) =>
    call.kind === "discard" ? { ...base, revision: "00000003", state: "cancelled" } : null,
  );
  const screen = await render(DownloadsList, { profile });

  await page.getByRole("button", { name: "Delete", exact: true }).click();

  expect(native.call).toHaveBeenCalledWith(profile, { kind: "discard", id: base.id });
  expect(native.call).not.toHaveBeenCalledWith(profile, { kind: "keep", id: base.id });
  await expect.element(page.getByText("Cancelled · example.com")).toBeVisible();
  await screen.unmount();
});

test("day headings follow the clock while the list stays open", async () => {
  vi.useFakeTimers({ toFake: ["Date"] });
  vi.setSystemTime(new Date(2026, 11, 9, 10, 0));
  serving(
    {
      ...base,
      revision: "00000002",
      state: "completed",
      received: "100",
      created_at: String(Math.floor(Date.now() / 1000)),
    },
    () => null,
  );
  const screen = await render(DownloadsList, { profile: "00000000000000000000000001" });

  await expect.element(page.getByText("Today", { exact: true })).toBeVisible();

  vi.setSystemTime(new Date(2026, 11, 10, 10, 0));
  document.dispatchEvent(new Event("visibilitychange"));
  await expect.element(page.getByText("Yesterday", { exact: true })).toBeVisible();
  await expect.element(page.getByText("Today", { exact: true })).not.toBeInTheDocument();

  // A month later with the same day of the month is still a different day.
  vi.setSystemTime(new Date(2027, 0, 10, 10, 0));
  document.dispatchEvent(new Event("visibilitychange"));
  await expect.element(page.getByText("Dec 9, 2026", { exact: true })).toBeVisible();
  await expect.element(page.getByText("Yesterday", { exact: true })).not.toBeInTheDocument();

  vi.useRealTimers();
  await screen.unmount();
});
