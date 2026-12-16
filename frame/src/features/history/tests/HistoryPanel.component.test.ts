import { afterEach, expect, test, vi } from "vitest";
import { render } from "vitest-browser-svelte";
import { page, userEvent } from "vitest/browser";
import "$styles/global.css";
import type {
  ClosedTabView,
  HistoryCall,
  HistoryResponse,
  HistoryVisitView,
} from "$shared/ipc/bindings";
import HistoryPanel from "../components/HistoryPanel.svelte";

const native = vi.hoisted(() => ({
  history: vi.fn(),
  open: vi.fn(async () => ({ accepted: true, operation_id: null })),
}));

vi.mock("$shared/ipc/bindings", async () => {
  const { mockBindings } = await import("$shared/testing/bindings");
  return mockBindings({
    historyCall: native.history as never,
    browserOpenUrl: native.open as never,
  });
});

afterEach(() => {
  vi.useRealTimers();
  vi.clearAllMocks();
  delete document.documentElement.dataset.theme;
});

function visit(title: string, agoSeconds: number): HistoryVisitView {
  const at = Math.floor(Date.now() / 1000) - agoSeconds;
  return {
    id: String(at * 1000 + Math.floor(Math.random() * 1000)),
    url: `https://example.com/${encodeURIComponent(title)}`,
    title,
    visited_at: String(at),
    icon: null,
  };
}

function closedTab(title: string): ClosedTabView {
  return { id: `closed-${title}`, url: `https://closed.example/${title}`, title, icon: null };
}

function serve(
  all: HistoryVisitView[],
  closed: ClosedTabView[] = [],
  replies: { read?: () => unknown; reopen?: (id: string) => unknown } = {},
) {
  native.history.mockImplementation(async (_profile: string, call: HistoryCall) => {
    if (call.kind === "closed_tabs")
      return replies.read ? replies.read() : { kind: "closed_tabs", tabs: closed.slice() };
    if (call.kind === "reopen_closed" && replies.reopen) return replies.reopen(call.id);
    if (call.kind === "reopen_closed") return { kind: "reopened" } satisfies HistoryResponse;
    if (call.kind !== "page") return { kind: "removed", count: 0 } satisfies HistoryResponse;
    const needle = call.query.toLowerCase();
    const visits = all.filter((entry) => !needle || entry.title.toLowerCase().includes(needle));
    return { kind: "page", visits, next: null } satisfies HistoryResponse;
  });
}

test("lists recent pages in the sidebar", async () => {
  serve([visit("Rust Book", 60), visit("Release Notes", 120)]);

  render(HistoryPanel, { profile: "profile", query: "" });

  await expect.element(page.getByText("Rust Book")).toBeVisible();
  await expect.element(page.getByText("Today")).toBeVisible();
});

test("retries a failed history search without dropping its query", async () => {
  serve([visit("Rust Book", 60), visit("Release Notes", 120)]);
  native.history.mockResolvedValueOnce({ kind: "error", error: "unavailable" });
  const screen = await render(HistoryPanel, { profile: "retry-profile", query: "rust" });

  await expect.element(screen.getByText("History could not be loaded.")).toBeVisible();
  await screen.getByRole("button", { name: "Try again", exact: true }).click();

  await expect.element(screen.getByText("Rust Book")).toBeVisible();
  await expect.element(screen.getByText("Release Notes")).not.toBeInTheDocument();
  await expect.element(screen.getByText("History could not be loaded.")).not.toBeInTheDocument();
  expect(native.history.mock.calls).toEqual([
    [
      "retry-profile",
      { kind: "page", query: "rust", range: "everything", before: null, limit: 100 },
    ],
    [
      "retry-profile",
      { kind: "page", query: "rust", range: "everything", before: null, limit: 100 },
    ],
  ]);
});

test("highlights the original title after a lowercase expansion", async () => {
  serve([visit("İstanbul News", 60)]);
  const screen = await render(HistoryPanel, { profile: "unicode-highlight", query: "news" });
  await expect.poll(() => screen.container.querySelector("mark")?.textContent).toBe("News");
});

test("takes its query from the frame that owns the field", async () => {
  serve([visit("Rust Book", 60), visit("Release Notes", 120)]);

  // ToolFrame owns the search input and persists its value per tool; the panel
  // only mirrors it into the session.
  render(HistoryPanel, { profile: "profile", query: "rust" });

  await expect.element(page.getByText("Rust Book")).toBeVisible();
  // The first request already carries the query, so the unfiltered list never
  // appears and then vanishes.
  expect(native.history.mock.calls[0]?.[1]).toMatchObject({ query: "rust" });
  expect(page.getByText("Release Notes").elements()).toHaveLength(0);
});

test("opens a page in the window the panel belongs to, not a tab it names", async () => {
  const only = visit("Rust Book", 60);
  serve([only]);
  render(HistoryPanel, { profile: "profile", query: "" });
  await expect.element(page.getByText("Rust Book")).toBeVisible();

  await page.getByText("Rust Book").click();

  await vi.waitFor(() => expect(native.open).toHaveBeenCalledWith(only.url, false));
});

test.each(["Control", "Meta"] as const)(
  "opens a history visit in a new tab with %s-click",
  async (modifier) => {
    const only = visit("Rust Book", 60);
    serve([only]);
    render(HistoryPanel, { profile: "profile", query: "" });
    await expect.element(page.getByText("Rust Book")).toBeVisible();

    await page.getByText("Rust Book").click({ modifiers: [modifier] });

    expect(native.open).toHaveBeenCalledExactlyOnceWith(only.url, true);
  },
);

test("says so when a profile has nothing recorded", async () => {
  serve([]);

  render(HistoryPanel, { profile: "empty", query: "" });

  await expect.element(page.getByText("Your browsing history belongs here")).toBeVisible();
});

test("lists the tabs closed lately above the history and reopens one by name", async () => {
  serve([visit("Rust Book", 60)], [closedTab("Docs"), closedTab("Mail")]);

  render(HistoryPanel, { profile: "profile", query: "" });

  await expect.element(page.getByText("Recently closed")).toBeVisible();
  await expect.element(page.getByText("Rust Book")).toBeVisible();
  await page.getByRole("button", { name: "Mail" }).click();

  await vi.waitFor(() =>
    expect(native.history).toHaveBeenCalledWith("profile", {
      kind: "reopen_closed",
      id: "closed-Mail",
    }),
  );
  expect(native.open).not.toHaveBeenCalled();
});

test.each(["refused", "malformed", "rejected", "duplicate"])(
  "a %s closed tab list can be retried without refetching visits",
  async (reason) => {
    const read = vi.fn().mockResolvedValue({ kind: "closed_tabs", tabs: [closedTab("Docs")] });
    if (reason === "rejected") read.mockRejectedValueOnce(new Error("offline"));
    else if (reason === "malformed")
      read.mockResolvedValueOnce({ kind: "closed_tabs", tabs: null });
    else if (reason === "duplicate")
      read.mockResolvedValueOnce({
        kind: "closed_tabs",
        tabs: [closedTab("Docs"), closedTab("Docs")],
      });
    else read.mockResolvedValueOnce({ kind: "error", error: "capacity" });
    serve([visit("Release notes", 60)], [], { read });
    const screen = await render(HistoryPanel, { profile: "busy", query: "" });

    await expect.element(screen.getByText("Release notes")).toBeVisible();
    const retry = screen.getByRole("button", { name: "Try again" });
    expect(retry.query()).not.toBeNull();
    (retry.element() as HTMLButtonElement).focus();
    await userEvent.keyboard("{Enter}");
    await expect.element(screen.getByRole("button", { name: "Docs" })).toHaveFocus();
    expect(retry.query()).toBeNull();
    expect(native.history.mock.calls.filter(([, call]) => call.kind === "page")).toHaveLength(1);
    expect(read).toHaveBeenCalledTimes(2);
  },
);

test("a failed reopen refreshes closed tabs without replaying the action", async () => {
  const tabs = [closedTab("Docs"), closedTab("Mail")];
  const reopen = vi
    .fn()
    .mockResolvedValueOnce({ kind: "error", error: "capacity" })
    .mockResolvedValueOnce({ kind: "reopened" });
  serve([], tabs, { reopen });
  const screen = await render(HistoryPanel, { profile: "blocked", query: "" });
  const mail = screen.getByRole("button", { name: "Mail" });
  await mail.click();
  expect(screen.getByRole("alert").query()).not.toBeNull();
  expect(reopen).toHaveBeenCalledExactlyOnceWith("closed-Mail");
  expect(native.history.mock.calls.filter(([, call]) => call.kind === "closed_tabs")).toHaveLength(
    2,
  );
  await mail.click();
  expect(reopen).toHaveBeenCalledTimes(2);
  expect(screen.getByRole("alert").query()).toBeNull();
  // Reopened can mean deferred. Keep the row while the host still returns it.
  expect(mail.query()).not.toBeNull();
});

test("a lost reopen reply leaves the closed list usable and ignores late failure", async () => {
  let refuse!: (error: Error) => void;
  const reopen = vi
    .fn()
    .mockReturnValueOnce(new Promise<never>((_, reject) => (refuse = reject)))
    .mockResolvedValueOnce({ kind: "reopened" });
  const tabs = [closedTab("Docs"), closedTab("Mail")];
  serve([], tabs, { reopen });
  const screen = await render(HistoryPanel, { profile: "lost", query: "" });
  const mail = screen.getByRole("button", { name: "Mail" });
  await expect.element(mail).toBeVisible();
  const button = mail.element() as HTMLButtonElement;
  vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout"] });
  button.click();
  button.click();
  expect(reopen).toHaveBeenCalledExactlyOnceWith("closed-Mail");
  await vi.advanceTimersByTimeAsync(8000);
  expect(screen.getByRole("alert").query()).not.toBeNull();
  expect(reopen).toHaveBeenCalledOnce();
  button.click();
  tabs.pop();
  await vi.advanceTimersByTimeAsync(0);
  refuse(new Error("late"));
  await vi.advanceTimersByTimeAsync(0);
  expect(reopen).toHaveBeenCalledTimes(2);
  expect(mail.query()).toBeNull();
  expect(screen.getByRole("button", { name: "Docs" }).query()).not.toBeNull();
  expect(screen.getByRole("alert").query()).toBeNull();
});

test("a slow reopen cannot report an error for a newer choice", async () => {
  let finish!: (value: HistoryResponse) => void;
  const reopen = vi
    .fn()
    .mockReturnValueOnce(new Promise<HistoryResponse>((resolve) => (finish = resolve)))
    .mockResolvedValueOnce({ kind: "reopened" });
  serve([], [closedTab("Docs"), closedTab("Mail")], { reopen });
  const screen = await render(HistoryPanel, { profile: "pending", query: "" });
  await screen.getByRole("button", { name: "Docs" }).click();
  await screen.getByRole("button", { name: "Mail" }).click();
  expect(reopen.mock.calls).toEqual([["closed-Docs"], ["closed-Mail"]]);
  finish({ kind: "error", error: "invalid" });
  await vi.waitFor(() =>
    expect(
      native.history.mock.calls.filter(([, call]) => call.kind === "closed_tabs"),
    ).toHaveLength(2),
  );
  expect(screen.getByRole("alert").query()).toBeNull();
});

test("a late reopen failure cannot affect the same closed tab ID in a new profile", async () => {
  let finish!: (value: HistoryResponse) => void;
  const reopen = vi
    .fn()
    .mockReturnValueOnce(new Promise<HistoryResponse>((resolve) => (finish = resolve)));
  serve([], [closedTab("Docs")], { reopen });
  const screen = await render(HistoryPanel, { profile: "first", query: "" });
  await screen.getByRole("button", { name: "Docs" }).click();
  await screen.rerender({ profile: "second" });
  await expect.element(screen.getByRole("button", { name: "Docs" })).toBeVisible();
  finish({ kind: "error", error: "invalid" });
  await new Promise((resolve) => setTimeout(resolve, 0));
  expect(screen.getByRole("alert").query()).toBeNull();
  expect(native.history.mock.calls.filter(([, call]) => call.kind === "closed_tabs")).toHaveLength(
    2,
  );
});

test("keeps the closed tabs out of the way of a search and of an empty list", async () => {
  serve([visit("Rust Book", 60)], [closedTab("Docs")]);
  render(HistoryPanel, { profile: "profile", query: "rust" });
  await expect.element(page.getByText("Rust Book")).toBeVisible();
  expect(page.getByText("Recently closed").elements()).toHaveLength(0);
  expect(native.history.mock.calls.some(([, call]) => call.kind === "closed_tabs")).toBe(false);
});

test("shows a few closed tabs and the rest on request", async () => {
  const many = ["A", "B", "C", "D", "E", "F", "G"].map(closedTab);
  serve([], many);

  render(HistoryPanel, { profile: "profile", query: "" });

  await expect.element(page.getByRole("button", { name: "E", exact: true })).toBeVisible();
  expect(page.getByRole("button", { name: "F", exact: true }).elements()).toHaveLength(0);
  await page.getByRole("button", { name: "Show more" }).click();
  await expect.element(page.getByRole("button", { name: "G", exact: true })).toBeVisible();
  await page.getByRole("button", { name: "Show fewer" }).click();
  expect(page.getByRole("button", { name: "G", exact: true }).elements()).toHaveLength(0);
});

test("the recently closed list starts collapsed for each profile", async () => {
  serve([], ["A", "B", "C", "D", "E", "F"].map(closedTab));
  const screen = await render(HistoryPanel, { profile: "first", query: "" });
  await screen.getByRole("button", { name: "Show more" }).click();
  await expect.element(screen.getByRole("button", { name: "F", exact: true })).toBeVisible();

  await screen.rerender({ profile: "second" });
  await expect.element(screen.getByRole("button", { name: "Show more" })).toBeVisible();
  await expect
    .element(screen.getByRole("button", { name: "F", exact: true }))
    .not.toBeInTheDocument();
});
