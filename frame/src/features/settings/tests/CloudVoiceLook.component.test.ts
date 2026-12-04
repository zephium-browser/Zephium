import "$styles/global.css";
import { afterEach, expect, test, vi } from "vitest";
import { render } from "vitest-browser-svelte";
import { page } from "vitest/browser";
import { accountFixture } from "$shared/testing/account";
import { keymap } from "$domain/keymap";
import { preferences } from "$domain/preferences";
import * as settings from "../lib/settings-state.svelte";
import { CLOUD_MOCK, cloudPreview } from "../lib/cloud";
import CloudPage from "../components/sections/CloudPage.svelte";
import SettingsLookStage from "./SettingsLookStage.svelte";

vi.mock("$domain/tabs", () => ({
  tabs: { profile: () => ({ id: "00000000000000000000000001", kind: "regular" }) },
}));
vi.mock("$shared/ipc/bindings", async () => {
  const known: Record<string, (...args: never[]) => Promise<unknown>> = {
    settingGet: async () => null,
    accountGet: async () => ({ account: accountFixture(), fault: null, retry_after: null }),
    keymapEntries: async () => [
      {
        id: "work.dictate",
        title: "Voice",
        group: "keys",
        accelerator: "CmdOrCtrl+Shift+D",
        default_accelerator: "CmdOrCtrl+Shift+D",
        customizable: true,
        customized: false,
      },
    ],
    voiceStatus: async () => ({
      version: 1,
      engines: ["on_device"],
      chosen: null,
      effective: "on_device",
      language: null,
      languages: ["en-US"],
      on_device: "en_US",
      microphone: "granted",
    }),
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
  keymap.dispose();
  settings.select("general");
});

const shots = "../../../../../target/look/shell";
const settle = (ms = 450) => new Promise((done) => setTimeout(done, ms));

test("one flag stands for every invented Cloud figure; without it the page says only what is true", async () => {
  expect(CLOUD_MOCK).toBe(true);
  const screen = await render(CloudPage, { preview: cloudPreview(false) });
  await expect.element(screen.getByText("Nothing used yet.")).toBeVisible();
  await expect.element(screen.getByText("Not set up yet")).toBeVisible();
  expect(screen.container.querySelector("progress")).toBeNull();
  expect(screen.container.textContent).not.toContain("Example figures");
});

test("invented figures say they are examples, and the plan button names the live Account it opens", async () => {
  const screen = await render(CloudPage, { preview: cloudPreview(true) });
  await expect.element(screen.getByText(/^Example figures, not your usage/)).toBeVisible();
  await expect
    .element(screen.getByRole("progressbar", { name: "Runner time, 3 of 10 hours, Example" }))
    .toBeVisible();
  await expect.element(screen.getByRole("button", { name: "Open Account" })).toBeVisible();
  await expect
    .element(screen.getByText(/live in your real Zephium account, not in this preview/))
    .toBeVisible();
  await screen.getByRole("button", { name: "Open Account" }).click();
  expect(settings.section()).toBe("account");
});

test("Zephium Cloud and Voice as Settings pages, both themes", async () => {
  await page.viewport(1200, 800);
  await preferences.init();
  await keymap.init();
  await render(SettingsLookStage);
  settings.handleNativeSection("settings.section.cloud");
  await expect
    .element(page.getByText("Keeps your agents and automations running while your Mac sleeps."))
    .toBeVisible();
  await expect.element(page.getByText("Not set up yet")).toBeVisible();
  await expect.element(page.getByRole("progressbar", { name: /^Runner time/ })).toBeVisible();
  for (const theme of ["light", "dark"]) {
    document.documentElement.dataset.theme = theme;
    await settle();
    await page.screenshot({ path: `${shots}/settings-cloud-${theme}.png` });
  }

  settings.handleNativeSection("settings.section.voice");
  await expect.element(page.getByRole("heading", { name: "Hold to talk" })).toBeVisible();
  await expect.element(page.getByText("Part of Zephium Cloud.")).toBeVisible();
  for (const theme of ["light", "dark"]) {
    document.documentElement.dataset.theme = theme;
    await settle();
    await page.screenshot({ path: `${shots}/settings-voice-${theme}.png` });
  }
  await page.getByRole("button", { name: "Change" }).click();
  expect(settings.section()).toBe("shortcuts");
  expect(settings.highlighted()).toBe("keymap.work.dictate");
});
