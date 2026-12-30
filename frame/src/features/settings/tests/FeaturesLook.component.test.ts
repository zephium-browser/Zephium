import "$styles/global.css";
import { afterEach, expect, test, vi } from "vitest";
import { cleanup, render } from "vitest-browser-svelte";
import { page } from "vitest/browser";
import { emitNativeEvent } from "$shared/testing/native-events";
import { accountFixture } from "$shared/testing/account";
import { preferences } from "$domain/preferences";
import * as settings from "../lib/settings-state.svelte";
import SettingsLookStage from "./SettingsLookStage.svelte";

const native = vi.hoisted(() => ({ settings: {} as Record<string, string> }));
vi.mock("$domain/tabs", () => ({
  tabs: { profile: () => ({ id: "00000000000000000000000001", kind: "regular" }) },
}));
// A look bench: what the shots depend on answers for real, the rest nothing.
vi.mock("$shared/ipc/bindings", async () => {
  const { entry, models } = await import("$shared/testing/work-models");
  const known: Record<string, (...args: never[]) => Promise<unknown>> = {
    settingGet: async (key: string) => native.settings[key] ?? null,
    accountGet: async () => ({
      account: accountFixture({ signed_in: true, email: "ada@example.com", plan: "pro" }),
      fault: null,
      retry_after: null,
    }),
    keymapEntries: async () => [],
    workLocalServers: async () => [],
    workMoreModels: async () => ({
      entries: [entry("compatible", "qwen3:32b", "qwen3:32b", false)],
      fault: null,
    }),
    voiceStatus: async () => ({
      version: 1,
      engines: ["on_device", "open_ai"],
      chosen: null,
      effective: "on_device",
      language: null,
      languages: ["en-US"],
      on_device: "en_US",
      microphone: "granted",
    }),
    workDecisionPreference: async () => ({
      version: 1,
      profile: "00000000000000000000000001",
      choice: "recommended",
      effective: "standard",
      typesafe_key_present: false,
      error: null,
    }),
    workModels: async () =>
      models({
        keys: {
          anthropic: "valid",
          open_ai: "valid",
          google: "set",
          deep_seek: "valid",
          open_router: "set",
          xai: "set",
          mistral: "invalid",
          groq: "set",
          cerebras: "set",
        },
        base: "http://localhost:11434/v1",
        lead: "anthropic/claude-opus-5-5",
      }),
  };
  return {
    commands: new Proxy(known, {
      get: (target, key) =>
        typeof key === "string" ? (target[key] ?? (async () => null)) : undefined,
    }),
  };
});

afterEach(async () => {
  await cleanup();
  preferences.dispose();
  native.settings = {};
  document.documentElement.dataset.theme = "dark";
});

const shots = "../../../../../target/look/settings";

async function openSettings(theme: string) {
  await page.viewport(1280, 1100);
  await preferences.init();
  document.documentElement.dataset.theme = theme;
  settings.select("features");
  const screen = await render(SettingsLookStage);
  return async (name: string, ready: string) => {
    // The heading precedes the lazy section. Wait for its content and entrance.
    await expect
      .poll(() => screen.container.querySelector(ready), { timeout: 5000 })
      .not.toBeNull();
    await document.fonts.ready;
    await Promise.allSettled(
      screen.container
        .getAnimations({ subtree: true })
        .filter((motion) => motion.effect?.getComputedTiming().iterations !== Infinity)
        .map((motion) => motion.finished),
    );
    await page.screenshot({ path: `${shots}/${name}-${theme}.png` });
  };
}

for (const theme of ["dark", "light"]) {
  test(`Features and the prompt to turn AI off (${theme})`, async () => {
    const shoot = await openSettings(theme);
    await shoot("features", '.feature[data-setting="ai.enabled"][data-on="true"]');
    await page.getByRole("switch", { name: "AI" }).click();
    await shoot("ai-confirm", ".confirm[open]");
    await page.getByRole("button", { name: "Cancel" }).click();
  });

  test(`Work settings and models (${theme})`, async () => {
    const shoot = await openSettings(theme);
    settings.select("work");
    await shoot("work-on", '[data-setting="work.screenshots"]');
    settings.select("ai");
    await shoot("models", '.ai-row .status[data-tone="valid"]');
  });

  test(`Features and Work with AI and notes off (${theme})`, async () => {
    const shoot = await openSettings(theme);
    emitNativeEvent("uiCommand", "preference.ai.enabled=false");
    emitNativeEvent("uiCommand", "preference.notes.enabled=false");
    await shoot("features-off", '.feature[data-setting="notes.enabled"][data-on="false"]');
    settings.select("work");
    await shoot("work-ai-off", ".work-note .link");
  });
}
