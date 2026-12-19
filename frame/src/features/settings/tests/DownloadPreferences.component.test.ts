import { expect, test, vi } from "vitest";
import { render } from "vitest-browser-svelte";
import DownloadPreferences from "../components/DownloadPreferences.svelte";

const host = vi.hoisted(() => ({ call: vi.fn() }));
const profile = "00000000000000000000000001";

vi.mock("$domain/tabs", () => ({
  tabs: { profile: () => ({ id: profile, kind: "regular" }) },
}));
vi.mock("$shared/ipc/bindings", async () => {
  const { mockBindings } = await import("$shared/testing/bindings");
  return mockBindings({ downloadCall: host.call });
});

test("a failed folder read can be retried without opening the directory picker", async () => {
  let finish!: (value: unknown) => void;
  const pending = new Promise((resolve) => {
    finish = resolve;
  });
  host.call
    .mockReset()
    .mockResolvedValueOnce({ kind: "error", error: "capacity" })
    .mockReturnValueOnce(pending);
  const screen = await render(DownloadPreferences);
  await expect
    .element(screen.getByText("Downloads are temporarily unavailable. Try again."))
    .toBeVisible();
  expect(screen.getByText("System Downloads folder").query()).toBeNull();
  const retry = screen.getByRole("button", { name: "Try again", exact: true });
  const button = retry.element();
  await retry.click();
  await expect.element(screen.getByText("Loading download preferences…")).toBeVisible();
  expect(retry.query()).toBe(button);
  await expect.element(retry).toBeDisabled();
  expect(screen.getByRole("button", { name: "Choose folder…" }).query()).toBeNull();
  finish({
    kind: "preferences",
    supported: true,
    preferences: { directory: "/Documents/Reports", ask_destination: true },
    site_downloads_require_confirmation: false,
  });
  await expect.element(screen.getByText("/Documents/Reports")).toBeVisible();
  await expect.element(screen.getByRole("button", { name: "Choose folder…" })).toBeEnabled();
  await expect
    .element(screen.getByRole("switch", { name: "Ask where to save each file" }))
    .toBeChecked();
  expect(host.call.mock.calls).toEqual([
    [profile, { kind: "preferences" }],
    [profile, { kind: "preferences" }],
  ]);
  await screen.unmount();
});

test("unsupported downloads do not offer a retry or claim the default directory", async () => {
  host.call.mockReset().mockResolvedValue({ kind: "error", error: "unsupported" });
  const screen = await render(DownloadPreferences);
  await expect
    .element(screen.getByText("Downloads are not supported on this platform yet."))
    .toBeVisible();
  expect(screen.getByRole("button", { name: "Try again" }).query()).toBeNull();
  expect(screen.getByText("System Downloads folder").query()).toBeNull();
  expect(host.call).toHaveBeenCalledTimes(1);
  await screen.unmount();
});
