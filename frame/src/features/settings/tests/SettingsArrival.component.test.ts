import "$styles/global.css";
import { afterEach, expect, test, vi } from "vitest";
import { render } from "vitest-browser-svelte";
import { page } from "vitest/browser";
import { preferences } from "$domain/preferences";
import * as settings from "../lib/settings-state.svelte";
import SettingsLookStage from "./SettingsLookStage.svelte";

const native = vi.hoisted(() => ({ settings: {} as Record<string, string> }));
vi.mock("$domain/tabs", () => ({
  tabs: { profile: () => ({ id: "00000000000000000000000001", kind: "regular" }) },
}));
vi.mock("$shared/ipc/bindings", async () => {
  const known: Record<string, (...args: never[]) => Promise<unknown>> = {
    settingGet: async (key: string) => native.settings[key] ?? null,
    settingSet: async (key: string, value: string) => {
      native.settings[key] = value;
      return { accepted: true, operation_id: null };
    },
    keymapEntries: async () => [],
  };
  return {
    commands: new Proxy(known, {
      get: (target, key) =>
        typeof key === "string" ? (target[key] ?? (async () => null)) : undefined,
    }),
  };
});

afterEach(() => {
  preferences.dispose();
  native.settings = {};
});

const view = () => document.querySelector<HTMLElement>(".settings-view")!;

test("Settings arrives drawn at full contrast, and only a later section rises in", async () => {
  await page.viewport(1200, 800);
  await preferences.init();
  settings.select("general");
  await render(SettingsLookStage);
  await expect.poll(() => document.querySelector(".settings-view")).not.toBeNull();
  expect(view().hasAttribute("data-arrived")).toBe(true);
  expect(view().getAnimations()).toHaveLength(0);
  expect(getComputedStyle(view()).opacity).toBe("1");

  settings.select("appearance");
  await expect.poll(() => view().hasAttribute("data-arrived")).toBe(false);
  expect(view().getAnimations().length).toBeGreaterThan(0);
});

test("the Desk page offers the plain page's own settings only once it is chosen", async () => {
  await page.viewport(1200, 800);
  await preferences.init();
  settings.select("newtab");
  const screen = await render(SettingsLookStage);
  await expect.element(screen.getByRole("heading", { level: 1, name: "Desk" })).toBeVisible();
  await expect.element(screen.getByRole("switch", { name: "Wordmark" })).toBeVisible();
  await expect.element(screen.getByText("Background", { exact: true })).not.toBeInTheDocument();
  await expect.element(screen.getByText("Figures", { exact: true })).not.toBeInTheDocument();

  await preferences.set("home.mode", "classic");
  await expect.element(screen.getByText("Figures", { exact: true })).toBeVisible();
  await expect.element(screen.getByRole("heading", { name: "The plain page" })).toBeVisible();
});
