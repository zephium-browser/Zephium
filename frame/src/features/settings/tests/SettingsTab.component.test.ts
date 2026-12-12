import "$styles/global.css";
import { afterEach, expect, test, vi } from "vitest";
import { render } from "vitest-browser-svelte";
import { preferences } from "$domain/preferences";
import TabsPage from "../components/sections/TabsPage.svelte";

const native = vi.hoisted(() => ({ stored: {} as Record<string, string> }));
vi.mock("$shared/ipc/bindings", async () => {
  const { mockBindings } = await import("$shared/testing/bindings");
  return mockBindings({
    settingGet: async (key) => native.stored[key] ?? null,
    settingSet: async (key, value) => {
      native.stored[key] = value;
      return { accepted: true, operation_id: null };
    },
  });
});

afterEach(() => preferences.dispose());

test("opening Settings in a tab is opt-in and follows the saved choice after a restart", async () => {
  await preferences.init();
  const first = await render(TabsPage);
  const label = { name: "Open Settings in a tab" };
  const toggle = first.getByRole("switch", label);
  await expect.element(toggle).not.toBeChecked();
  await toggle.click();
  await expect.poll(() => preferences.value("tabs.settings-tab")).toBe("true");
  expect(native.stored).toEqual({ "tabs.settings-tab": "true" });
  await first.unmount();
  preferences.dispose();

  await preferences.init();
  const second = await render(TabsPage);
  await expect.element(second.getByRole("switch", label)).toBeChecked();
  await second.getByRole("switch", label).click();
  await expect.poll(() => native.stored["tabs.settings-tab"]).toBe("false");
});
