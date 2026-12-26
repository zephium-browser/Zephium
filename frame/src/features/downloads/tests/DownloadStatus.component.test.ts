import { afterEach, expect, test, vi } from "vitest";
import { flushSync } from "svelte";
import { page, userEvent } from "vitest/browser";
import { render } from "vitest-browser-svelte";
import type { DownloadCall, DownloadView } from "$shared/ipc/bindings";
import "$styles/global.css";
import DownloadStatus from "../components/DownloadStatus.svelte";

const native = vi.hoisted(() => ({
  call: vi.fn(),
  listener: null as null | ((event: { payload: { profile: string } }) => void),
}));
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

afterEach(() => {
  delete document.documentElement.dataset.reduceMotion;
});

const profile = "00000000000000000000000001";
const entry: DownloadView = {
  id: "00000000000000000000000009",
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

function serving(initial: DownloadView, next: (call: DownloadCall) => DownloadView | null) {
  let current = initial;
  native.call.mockReset();
  native.call.mockImplementation(async (_profile: string, call: DownloadCall) => {
    if (call.kind === "updates")
      return {
        kind: "updates",
        cleanup: { running: false, error: null },
        entries: [current],
        removed: [],
      };
    if (call.kind === "list")
      return {
        kind: "page",
        cleanup: { running: false, error: null },
        entries: [current],
        next: null,
        supported: true,
      };
    const changed = next(call);
    if (changed) current = changed;
    return { kind: "accepted" };
  });
}

test("the in-app reduce-motion switch stills the card, its track and the sweep", async () => {
  serving({ ...entry, total: null }, () => null);
  const screen = await render(DownloadStatus, { props: { profile, onopen: () => {} } });
  await expect.element(page.getByText("setup.exe", { exact: true })).toBeVisible();
  const card = screen.container.querySelector(".download-card");
  const bar = screen.container.querySelector(".track i");
  if (!(card instanceof HTMLElement) || !(bar instanceof HTMLElement))
    throw new Error("the card draws its progress track");
  expect(getComputedStyle(card).animationName).not.toBe("none");
  expect(getComputedStyle(bar).animationName).not.toBe("none");
  expect(getComputedStyle(bar).transitionProperty).not.toBe("none");

  document.documentElement.dataset.reduceMotion = "true";

  expect(getComputedStyle(card).animationName).toBe("none");
  expect(getComputedStyle(bar).animationName).toBe("none");
  expect(getComputedStyle(bar).transitionProperty).toBe("none");
});

test("a file held for its type asks in the card, with the choice under the question", async () => {
  serving({ ...entry, revision: "00000002", state: "held", received: "100" }, (call) =>
    call.kind === "keep" ? { ...entry, revision: "00000003", state: "completed" } : null,
  );
  await render(DownloadStatus, { props: { profile, onopen: () => {} } });

  await expect.element(page.getByText("setup.exe", { exact: true })).toBeVisible();
  await expect
    .element(page.getByText("This type of file can harm your computer. Keep it?"))
    .toBeVisible();
  await expect
    .element(page.getByRole("button", { name: "Cancel", exact: true }))
    .not.toBeInTheDocument();

  await page.getByRole("button", { name: "Keep", exact: true }).click();

  expect(native.call).toHaveBeenCalledWith(profile, { kind: "keep", id: entry.id });
  await expect
    .element(page.getByRole("button", { name: "Keep", exact: true }))
    .not.toBeInTheDocument();
});

test("a download in flight offers Pause beside Cancel", async () => {
  serving(entry, (call) =>
    call.kind === "pause" ? { ...entry, revision: "00000002", state: "paused" } : null,
  );
  await render(DownloadStatus, { props: { profile, onopen: () => {} } });

  await page.getByRole("button", { name: "Pause", exact: true }).click();

  expect(native.call).toHaveBeenCalledWith(profile, { kind: "pause", id: entry.id });
  await expect.element(page.getByText("Paused", { exact: true })).toBeVisible();
  await expect.element(page.getByRole("button", { name: "Cancel", exact: true })).toBeVisible();
});

test("the card sits flush with the column's edges, which the window already insets", async () => {
  serving(entry, () => null);
  const screen = await render(DownloadStatus, { props: { profile, onopen: () => {} } });
  await expect.element(page.getByText("setup.exe", { exact: true })).toBeVisible();
  const card = screen.container.querySelector(".download-card")!.getBoundingClientRect();
  const column = screen.container.getBoundingClientRect();
  expect(card.left).toBe(column.left);
  expect(card.right).toBe(column.right);
});

function moveOffCards() {
  return userEvent.hover(document.documentElement, {
    position: { x: 1, y: window.innerHeight - 1 },
  });
}

test("a dismissal in progress belongs to the profile that started it", async () => {
  await moveOffCards();
  vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout"] });
  try {
    serving({ ...entry, state: "cancelled" }, () => null);
    const screen = await render(DownloadStatus, { props: { profile, onopen: () => {} } });
    await vi.advanceTimersByTimeAsync(0);
    flushSync();
    screen.container.querySelector<HTMLButtonElement>('button[aria-label="Dismiss"]')!.click();
    flushSync();
    expect(screen.container.querySelector(".leaving")).not.toBeNull();

    // Each profile owns its ids. A matching snapshot is a separate card.
    serving({ ...entry, state: "cancelled", filename: "second.txt" }, () => null);
    await screen.rerender({ profile: "00000000000000000000000002" });
    await vi.advanceTimersByTimeAsync(200);
    flushSync();
    expect(screen.container.textContent).toContain("second.txt");
    expect(screen.container.querySelector(".leaving")).toBeNull();
    await screen.unmount();
  } finally {
    vi.useRealTimers();
  }
});

test("a finished card stays while its action has focus", async () => {
  await moveOffCards();
  vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout"] });
  try {
    serving({ ...entry, revision: "00000002", state: "completed", received: "100" }, () => null);
    const screen = await render(DownloadStatus, { props: { profile, onopen: () => {} } });
    await vi.advanceTimersByTimeAsync(0);
    flushSync();
    const reveal = screen.container.querySelector<HTMLButtonElement>(
      'button[aria-label="Show in folder"]',
    )!;
    await vi.advanceTimersByTimeAsync(4050);
    flushSync();
    expect(screen.container.querySelector(".leaving")).not.toBeNull();
    reveal.focus();
    flushSync();
    await vi.advanceTimersByTimeAsync(6000);
    expect(document.activeElement).toBe(reveal);
    expect(screen.container.querySelector(".leaving")).toBeNull();
    reveal.blur();
    flushSync();
    await vi.advanceTimersByTimeAsync(4200);
    expect(screen.container.querySelector(".download-card")).toBeNull();
    await screen.unmount();
  } finally {
    vi.useRealTimers();
  }
});

test("a card dismissed under the pointer lets the next one leave", async () => {
  let current: DownloadView = {
    ...entry,
    revision: "00000002",
    filename: "first.exe",
    state: "cancelled",
  };
  native.call.mockReset();
  native.call.mockImplementation(async (_profile: string, call: DownloadCall) => {
    if (call.kind === "updates")
      return {
        kind: "updates",
        cleanup: { running: false, error: null },
        entries: [current],
        removed: [],
      };
    if (call.kind === "list")
      return {
        kind: "page",
        cleanup: { running: false, error: null },
        entries: [current],
        next: null,
        supported: true,
      };
    return { kind: "accepted" };
  });
  const screen = await render(DownloadStatus, { props: { profile, onopen: () => {} } });
  await expect.element(page.getByText("first.exe", { exact: true })).toBeVisible();

  // The pointer rests on the card as its Dismiss is pressed (a scripted
  // press moves nothing), and the card goes with the pointer still on it.
  await page.getByText("first.exe", { exact: true }).hover();
  screen.container.querySelector<HTMLButtonElement>(`button[aria-label="Dismiss"]`)!.click();
  await expect
    .element(page.getByRole("button", { name: "Dismiss", exact: true }))
    .not.toBeInTheDocument();

  // The pointer then moves away while the card is gone, so no pointerleave
  // ever reaches it.
  await moveOffCards();

  // Another download finishes while the pointer has not come back.
  current = {
    ...entry,
    id: "00000000000000000000000010",
    revision: "00000003",
    filename: "second.exe",
    state: "cancelled",
  };
  native.listener?.({ payload: { profile } });
  await expect.element(page.getByText("second.exe", { exact: true })).toBeVisible();

  // It leaves on its own, like any card the pointer is not on.
  await new Promise((resolve) => setTimeout(resolve, 3800));
  expect(screen.container.querySelector(".download-card")).toBeNull();
  await screen.unmount();
});

test("a held decision stays in the card while a newer download runs", async () => {
  const held: DownloadView = {
    ...entry,
    id: "00000000000000000000000002",
    revision: "00000002",
    state: "held",
    received: "100",
  };
  const newer: DownloadView = {
    ...entry,
    id: "00000000000000000000000003",
    revision: "00000003",
    filename: "later.zip",
  };
  native.call.mockReset();
  native.call.mockImplementation(async (_profile: string, call: DownloadCall) => {
    if (call.kind === "updates")
      return {
        kind: "updates",
        cleanup: { running: false, error: null },
        entries: [newer, held],
        removed: [],
      };
    if (call.kind === "list")
      return {
        kind: "page",
        cleanup: { running: false, error: null },
        entries: [newer, held],
        next: null,
        supported: true,
      };
    return { kind: "accepted" };
  });
  await render(DownloadStatus, { props: { profile, onopen: () => {} } });

  await expect
    .element(page.getByText("This type of file can harm your computer. Keep it?"))
    .toBeVisible();
  await expect.element(page.getByRole("button", { name: "Keep", exact: true })).toBeVisible();
  await expect.element(page.getByText("+1 more", { exact: true })).toBeVisible();
});
