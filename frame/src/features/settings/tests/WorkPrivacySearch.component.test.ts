import "$styles/global.css";
import { afterEach, expect, test, vi } from "vitest";
import { page } from "vitest/browser";
import { render } from "vitest-browser-svelte";
import Settings from "../components/Settings.svelte";
import * as settings from "../lib/settings-state.svelte";

const profile = "00000000000000000000000001";
vi.mock("$domain/tabs", () => ({
  tabs: { profile: () => ({ id: profile, kind: "regular" }) },
}));
vi.mock("$shared/ipc/bindings", async () => {
  const { mockBindings } = await import("$shared/testing/bindings");
  return mockBindings({
    workScreenshotSites: async () => ({ version: 1, profile, sites: [], error: null }),
  });
});

afterEach(() => settings.select("general"));

test.each([
  ["Let Work look at pages", "work.screenshots"],
  ["Sites Work may look at", "work.screenshot-sites"],
  ["Work's website data", "work.website-data"],
])("selecting %s focuses its row once Work loads", async (label, target) => {
  await page.viewport(860, 520);
  settings.setQuery(label);
  const screen = await render(Settings);
  await screen.getByText(label, { exact: true }).click();
  const row = () => screen.container.querySelector('[data-highlighted="true"]');
  await expect.poll(() => row()?.getAttribute("data-setting")).toBe(target);
  expect(document.activeElement).toBe(row());
  expect(settings.query()).toBe("");
});
