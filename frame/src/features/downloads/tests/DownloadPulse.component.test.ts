import { expect, test, vi } from "vitest";
import { render } from "vitest-browser-svelte";
import type { DownloadCall, DownloadView } from "$shared/ipc/bindings";
import DownloadPulse from "../components/DownloadPulse.svelte";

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

const shown = vi.hoisted(() => [] as string[]);
vi.mock("$session/notice.svelte", () => ({
  show: (text: string) => shown.push(text),
  dismiss: () => {},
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

function serving(initial: DownloadView, next: (call: DownloadCall) => DownloadView | null) {
  shown.length = 0;
  native.listener = null;
  native.call.mockReset();
  let current = initial;
  native.call.mockImplementation(async (_profile: string, call: DownloadCall) => {
    if (call.kind === "list")
      return {
        kind: "page",
        cleanup: { running: false, error: null },
        entries: [current],
        next: null,
        supported: true,
      };
    if (call.kind === "updates")
      return {
        kind: "updates",
        cleanup: { running: false, error: null },
        entries: [current],
        removed: [],
      };
    const changed = next(call);
    if (changed) current = changed;
    return { kind: "accepted" };
  });
}

test("a download that was already there when the pulse mounted is not announced", async () => {
  serving(entry, () => null);
  const screen = await render(DownloadPulse, { props: { profile } });
  await new Promise((resolve) => setTimeout(resolve, 100));
  expect(shown).toEqual([]);
  await screen.unmount();
});

test("a recovered snapshot establishes the baseline without an announcement", async () => {
  shown.length = 0;
  serving(entry, () => null);
  native.call.mockResolvedValueOnce({ kind: "error", error: "unavailable" });
  const screen = await render(DownloadPulse, { props: { profile } });
  await new Promise((resolve) => setTimeout(resolve, 100));
  native.listener?.({ payload: { profile } });
  await new Promise((resolve) => setTimeout(resolve, 100));
  expect(shown).toEqual([]);
  await screen.unmount();
});

test("a download that starts after the pulse mounted is announced once", async () => {
  serving(entry, () => null);
  const screen = await render(DownloadPulse, { props: { profile } });
  await new Promise((resolve) => setTimeout(resolve, 100));
  const later: DownloadView = {
    ...entry,
    id: "00000000000000000000000010",
    revision: "00000002",
  };
  native.call.mockImplementation(async (_profile: string, call: DownloadCall) =>
    call.kind === "updates"
      ? {
          kind: "updates",
          cleanup: { running: false, error: null },
          entries: [entry, later],
          removed: [],
        }
      : {
          kind: "page",
          cleanup: { running: false, error: null },
          entries: [entry],
          next: null,
          supported: true,
        },
  );
  native.listener?.({ payload: { profile } });
  await expect.poll(() => shown).toEqual(["Download started"]);
  await screen.unmount();
});
