import "$styles/global.css";
import { afterEach, expect, test, vi } from "vitest";
import { userEvent } from "vitest/browser";
import { render } from "vitest-browser-svelte";
import type { DownloadCall, DownloadPreferences as Saved } from "$shared/ipc/bindings";
import DownloadPreferences from "../components/DownloadPreferences.svelte";

const native = vi.hoisted(() => ({
  saved: {
    ask_destination: false,
    directory: null,
    directory_identity: null,
    auto_allow_sites: false,
  } as Saved,
  calls: [] as { profile: string; call: DownloadCall }[],
}));

vi.mock("$domain/tabs", () => ({ tabs: { profile: () => ({ id: "space-a" }) } }));
vi.mock("$shared/ipc/bindings", async () => {
  const { mockBindings } = await import("$shared/testing/bindings");
  return mockBindings({
    downloadCall: async (profile: string, call: DownloadCall) => {
      native.calls.push({ profile, call });
      if (call.kind === "set_auto_allow_sites") {
        native.saved = { ...native.saved, auto_allow_sites: call.enabled };
      }
      return {
        kind: "preferences" as const,
        preferences: native.saved,
        supported: true,
        site_downloads_require_confirmation: false,
      };
    },
  });
});

afterEach(() => {
  native.calls = [];
  native.saved = { ...native.saved, auto_allow_sites: false };
});

test("Auto-allow downloads is off by default and is saved for this Space", async () => {
  const screen = await render(DownloadPreferences);
  const toggle = screen.getByRole("switch", { name: "Auto-allow downloads" });
  await expect.element(toggle).not.toBeChecked();
  await expect.element(toggle).toBeEnabled();
  await userEvent.click(toggle);
  await expect.element(toggle).toBeChecked();
  expect(native.calls.at(-1)).toEqual({
    profile: "space-a",
    call: { kind: "set_auto_allow_sites", enabled: true },
  });
  await expect
    .element(screen.getByText("Sites you blocked stay blocked.", { exact: false }))
    .toBeVisible();
});
