import { expect, test, vi } from "vitest";
import { page } from "vitest/browser";
import { render } from "vitest-browser-svelte";
import type { DownloadCall, DownloadView } from "$shared/ipc/bindings";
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

test("a retry that fails again is announced after the first card was dismissed", async () => {
  let current: DownloadView = { ...entry, revision: "00000002", state: "failed", error: "network" };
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
  await expect.element(page.getByText("setup.exe", { exact: true })).toBeVisible();
  await page.getByRole("button", { name: "Dismiss", exact: true }).click();
  await vi.waitFor(() => expect(screen.container.querySelector(".download-card")).toBeNull());

  // Retry from the downloads list: the card follows it again while it runs.
  current = { ...entry, revision: "00000003", state: "receiving", received: "50" };
  native.listener?.({ payload: { profile } });
  await expect.element(page.getByText("setup.exe", { exact: true })).toBeVisible();

  // It fails a second time: the card must show that failure, not stay dismissed.
  current = { ...entry, revision: "00000004", state: "failed", error: "network" };
  native.listener?.({ payload: { profile } });
  await expect.element(page.getByRole("button", { name: "Dismiss", exact: true })).toBeVisible();
  await screen.unmount();
});
