import "$styles/global.css";
import { afterEach, expect, test, vi } from "vitest";
import { render } from "vitest-browser-svelte";
import { preferences } from "$domain/preferences";
import TabsPage from "../components/sections/TabsPage.svelte";

const native = vi.hoisted(() => ({ get: vi.fn(), set: vi.fn() }));
vi.mock("$shared/ipc/bindings", async () => {
  const { mockBindings } = await import("$shared/testing/bindings");
  return mockBindings({
    settingGet: native.get,
    settingSet: native.set,
    searchShortcutDefaults: async () => [],
  });
});

afterEach(() => {
  preferences.dispose();
  vi.resetAllMocks();
});

const label = "Picture-in-picture when switching apps";

test("app switching is opt-in and writes only the app preference", async () => {
  native.get.mockResolvedValue(null);
  await preferences.init();
  const screen = await render(TabsPage);
  const apps = screen.getByRole("switch", { name: label });
  const tabs = screen.getByRole("switch", { name: "Automatic picture-in-picture" });
  await expect.element(tabs).toBeChecked();
  await expect.element(apps).not.toBeChecked();

  native.set.mockResolvedValueOnce({ accepted: true, operation_id: null });
  native.get.mockResolvedValueOnce("true");
  await apps.click();
  await expect.poll(() => preferences.value("tabs.app-pip")).toBe("true");
  await expect.element(apps).toBeChecked();
  await expect.element(tabs).toBeChecked();
  expect(native.set.mock.calls).toEqual([["tabs.app-pip", "true"]]);
});

test("app and tab switches load independently", async () => {
  native.get.mockImplementation(async (key: string) =>
    key === "tabs.app-pip" ? "true" : key === "tabs.automatic-pip" ? "false" : null,
  );
  await preferences.init();
  const screen = await render(TabsPage);
  await expect.element(screen.getByRole("switch", { name: label })).toBeChecked();
  await expect
    .element(screen.getByRole("switch", { name: "Automatic picture-in-picture" }))
    .not.toBeChecked();
  expect(native.set).not.toHaveBeenCalled();
});
