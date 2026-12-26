import { afterEach, expect, test, vi } from "vitest";
import { render } from "vitest-browser-svelte";
import { page } from "vitest/browser";
import { preferences } from "$domain/preferences";
import { applyLanguage } from "$shared/lib/locale.svelte";
import { searchSettings } from "../lib/settings-model";
import AppearancePage from "../components/sections/AppearancePage.svelte";

const native = vi.hoisted(() => ({
  settings: {} as Record<string, string>,
  titleBarUnavailable: false,
}));
vi.mock("$shared/platform", async (original) => ({
  ...(await original<typeof import("$shared/platform")>()),
  IS_WINDOWS: true,
  IS_MAC: false,
}));
vi.mock("$shared/ipc/bindings", async () => {
  const { mockBindings } = await import("$shared/testing/bindings");
  return mockBindings({
    settingGet: async (key) => {
      if (key === "ui.windows-title-bar" && native.titleBarUnavailable) throw new Error("offline");
      return native.settings[key] ?? null;
    },
    settingSet: async (key, value) => {
      native.settings[key] = value;
      return { accepted: true, operation_id: null };
    },
  });
});
afterEach(() => {
  native.titleBarUnavailable = false;
  preferences.dispose();
});

test("search finds the title bar with the Japanese spelling", async () => {
  try {
    await applyLanguage("ja");
    expect(searchSettings("タイトルバー").map((field) => field.target)).toContain(
      "appearance.title-bar",
    );
  } finally {
    await applyLanguage("en");
  }
});

test("Windows offers all five materials and saves the selected backdrop", async () => {
  await preferences.init();
  const screen = await render(AppearancePage);
  await screen.getByRole("button", { name: "Window material" }).click();
  expect(
    page
      .getByRole("option")
      .elements()
      .map((option) => option.textContent?.trim()),
  ).toEqual(["Automatic", "Mica", "Mica Alt", "Acrylic", "None"]);
  await page.getByRole("option", { name: "Mica Alt", exact: true }).click();
  await expect.poll(() => native.settings["ui.material"]).toBe("mica_alt");
});

test("the system title bar is opt-in and follows the saved choice after a restart", async () => {
  delete native.settings["ui.windows-title-bar"];
  await preferences.init();
  const screen = await render(AppearancePage);
  const titleBar = page.getByRole("switch", { name: "Always show the Windows title bar" });
  await expect.element(titleBar).not.toBeChecked();
  expect(screen.container.textContent).toContain("Restart Zephium to apply changes");
  await titleBar.click();
  await expect.poll(() => native.settings["ui.windows-title-bar"]).toBe("true");
  await screen.unmount();
  preferences.dispose();

  await preferences.init();
  await render(AppearancePage);
  await expect.element(titleBar).toBeChecked();
  await titleBar.click();
  await expect.poll(() => native.settings["ui.windows-title-bar"]).toBe("false");
});

test("the title bar switch waits for its saved value when startup cannot read it", async () => {
  native.settings["ui.windows-title-bar"] = "true";
  native.titleBarUnavailable = true;
  await preferences.init();
  const screen = await render(AppearancePage);
  const titleBar = screen.getByRole("switch", { name: "Always show the Windows title bar" });
  const retry = screen.getByRole("button", { name: /Try again.*Windows title bar/ });
  await expect.element(retry).toBeEnabled();
  expect(titleBar.elements()).toHaveLength(0);
  native.titleBarUnavailable = false;
  await retry.click();
  await expect.element(titleBar).toBeChecked();
});
