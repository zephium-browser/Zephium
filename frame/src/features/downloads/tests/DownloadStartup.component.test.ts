import { expect, test, vi } from "vitest";
import { render } from "vitest-browser-svelte";
import * as attention from "$session/attention.svelte";
import type { DownloadView } from "$shared/ipc/bindings";
import "$styles/global.css";
import { DownloadStatus } from "../index";

const native = vi.hoisted(() => ({
  call: vi.fn(),
  loading: false,
  pause: null as null | Promise<void>,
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

vi.mock("../lib/transfer", async (original) => {
  native.loading = true;
  await native.pause;
  return original<typeof import("../lib/transfer")>();
});

const profile = "00000000000000000000000001";
const entry: DownloadView = {
  id: "00000000000000000000000009",
  revision: "00000001",
  created_at: "1",
  filename: "first.zip",
  source: "https://example.com",
  source_is_context: false,
  state: "held",
  received: "10",
  total: "100",
  error: null,
  insecure: false,
};

test("the first held download raises the sidebar while the card loads", async () => {
  let records: DownloadView[] = [];
  native.call.mockImplementation(async () => ({
    kind: "updates",
    cleanup: { running: false, error: null },
    entries: records,
    removed: [],
  }));
  const screen = await render(DownloadStatus, { profile, onopen: () => {} });
  expect(native.call).toHaveBeenCalledExactlyOnceWith(profile, { kind: "updates" });
  expect(native.loading).toBe(false);
  expect(attention.wanted()).toBe(false);

  let finish!: () => void;
  native.pause = new Promise((resolve) => (finish = resolve));
  try {
    records = [entry];
    native.listener?.({ payload: { profile } });
    await expect.poll(() => native.loading).toBe(true);
    expect(attention.wanted()).toBe(true);
    await expect.element(screen.getByRole("status")).toBeVisible();

    records = [{ ...entry, filename: "second.zip" }];
    await screen.rerender({ profile: "00000000000000000000000002" });
  } finally {
    finish();
  }
  await expect.element(screen.getByText("second.zip")).toBeVisible();
  expect(screen.container.textContent).not.toContain("first.zip");
  await expect.element(screen.getByRole("button", { name: "Keep", exact: true })).toBeVisible();
  await screen.unmount();
  expect(attention.wanted()).toBe(false);
  expect(native.listener).toBeNull();
});
