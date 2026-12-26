import { expect, it, vi } from "vitest";
import { render } from "svelte/server";
import type { UpdateRetryReason } from "$shared/ipc/bindings";
import AboutPage from "../components/sections/AboutPage.svelte";

const fixture = vi.hoisted(() => ({ mac: false, reason: null as UpdateRetryReason | null }));

vi.mock("$shared/platform", () => ({
  get IS_MAC() {
    return fixture.mac;
  },
  get IS_WINDOWS() {
    return !fixture.mac;
  },
}));
vi.mock("$domain/updates", () => ({
  updates: {
    status: () => ({ state: "ready", version: "1.0.5", retry_reason: fixture.reason }),
    pendingRelaunch: () => false,
  },
  releaseNotesUrl: () => "",
  systemUpdateTarget: () => null,
}));

it.each([true, false])("About localizes update reasons and install timing (mac=%s)", (mac) => {
  fixture.mac = mac;
  for (const [value, message] of [
    [
      "previousInstallIncomplete",
      "The previous update did not finish. Your downloaded update is still ready to install.",
    ],
    ["activityCheckFailed", "Couldn’t check for active downloads. Try again."],
    [
      "workNotSaved",
      "Your work could not be saved. The update is still ready; try again after saving.",
    ],
  ] as const) {
    fixture.reason = value;
    const html = render(AboutPage).body;
    expect(html).toContain(mac ? "Docs" : "Help");
    expect(html).toContain(message);
    expect(html).toContain(
      "New versions download in the background and install when you relaunch.",
    );
  }
});
