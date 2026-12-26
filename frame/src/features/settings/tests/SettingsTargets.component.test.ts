import { afterEach, expect, test, vi } from "vitest";
import { render } from "vitest-browser-svelte";
import { userEvent } from "vitest/browser";
import { emitNativeEvent } from "$shared/testing/native-events";
import { preferences } from "$domain/preferences";
import * as settings from "../lib/settings-state.svelte";
import Settings from "../components/Settings.svelte";

const native = vi.hoisted(() => ({ get: vi.fn(), set: vi.fn() }));

vi.mock("$shared/platform", () => ({ IS_MAC: true, IS_WINDOWS: false }));
vi.mock("$shared/ipc/bindings", async () => {
  const { mockBindings } = await import("$shared/testing/bindings");
  return mockBindings({ settingGet: native.get, settingSet: native.set });
});

afterEach(() => {
  settings.select("general");
  preferences.dispose();
  vi.resetAllMocks();
  delete document.documentElement.dataset.material;
});

const cases = [
  ["Startup pages", "general.startup-pages", "general.startup", "tabs.startup", "pages"],
  ["Proxy address", "network.proxy-address", "network.proxy", "network.proxy", "http"],
  ["Darken the image", "ntp.dim", "ntp.background", "ui.newtab-background", "image"],
  ["Window tint", "appearance.tint", "appearance.material", "ui.material", "vibrancy"],
] as const;

for (const [query, field, parent, key, value] of cases) {
  test.each([true, false])(
    `search for ${field} lands on a visible row (shown=%s)`,
    async (shown) => {
      native.get.mockImplementation(async (name: string) => (shown && name === key ? value : null));
      if (key === "ui.material") document.documentElement.dataset.material = shown ? value : "none";
      await preferences.init();
      settings.setQuery(query);
      const screen = await render(Settings);
      const result = screen.getByRole("button", { name: new RegExp(query, "iu") });
      await expect.element(result).toBeVisible();
      (result.element() as HTMLButtonElement).focus();
      await userEvent.keyboard("{Enter}");

      const expected = shown ? field : parent;
      await expect
        .poll(() => document.activeElement?.getAttribute("data-setting"), { timeout: 5000 })
        .toBe(expected);
      expect(document.activeElement?.getAttribute("data-highlighted")).toBe("true");
      expect(native.set).not.toHaveBeenCalled();

      if (!shown && key === "tabs.startup") {
        const control = document.activeElement!.querySelector("button")!;
        control.focus();
        emitNativeEvent("uiCommand", "preference.tabs.startup=pages");
        await expect
          .poll(() => screen.container.querySelector('[data-setting="general.startup-pages"]'))
          .not.toBeNull();
        expect(document.activeElement).toBe(control);
      }
    },
  );
}
