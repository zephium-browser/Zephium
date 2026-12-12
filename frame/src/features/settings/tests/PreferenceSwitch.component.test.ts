import "$styles/global.css";
import { afterEach, expect, test, vi } from "vitest";
import { render } from "vitest-browser-svelte";
import { preferences } from "$domain/preferences";
import PreferenceSwitch from "../components/PreferenceSwitch.svelte";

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

test("a refused preference stays checked and can be retried", async () => {
  native.get.mockResolvedValue(null);
  await preferences.init();
  const screen = await render(PreferenceSwitch, {
    id: "tabs.automatic-pip",
    preference: "tabs.automatic-pip",
  });
  const control = screen.getByRole("switch", { name: "Automatic picture-in-picture" });
  await expect.element(control).toBeChecked();

  native.set.mockResolvedValueOnce({ accepted: false, operation_id: null });
  await control.click();
  await expect.poll(() => preferences.saveFailed()).toBe(true);
  expect(control.element()).toHaveAttribute("aria-checked", "true");

  let read!: (value: string) => void;
  native.set.mockResolvedValueOnce({ accepted: true, operation_id: null });
  native.get.mockReturnValueOnce(new Promise<string>((resolve) => (read = resolve)));
  await control.click();
  await expect.element(control).toBeDisabled();
  expect(control.element()).toHaveAttribute("aria-checked", "true");
  read("false");
  await expect.element(control).not.toBeChecked();
  await expect.element(control).toBeEnabled();
  expect(native.set.mock.calls).toEqual([
    ["tabs.automatic-pip", "false"],
    ["tabs.automatic-pip", "false"],
  ]);
});
