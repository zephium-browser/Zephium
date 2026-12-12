import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { render } from "vitest-browser-svelte";
import { preferences } from "$domain/preferences";
import FontPicker from "../components/appearance/FontPicker.svelte";

const native = vi.hoisted(() => ({ settings: {} as Record<string, string> }));
vi.mock("$shared/ipc/bindings", async () => {
  const { mockBindings } = await import("$shared/testing/bindings");
  return mockBindings({
    settingGet: async (key: string) => native.settings[key] ?? null,
    settingSet: async (key: string, value: string) => {
      native.settings[key] = value;
      return { accepted: true, operation_id: null };
    },
  });
});

beforeEach(async () => {
  native.settings = { "ui.font": "system" };
  await preferences.init();
});

afterEach(() => preferences.dispose());

test("an arrow key leaves focus on the face it chose once the choice saves", async () => {
  const screen = await render(FontPicker);
  const group = screen.getByRole("radiogroup", { name: "Interface font" }).element();
  screen.getByRole("radio", { name: "System" }).element().focus();
  group.dispatchEvent(
    new KeyboardEvent("keydown", { key: "ArrowRight", bubbles: true, cancelable: true }),
  );
  await expect.poll(() => preferences.value("ui.font")).toBe("rounded");
  await expect.poll(() => document.activeElement?.getAttribute("data-face")).toBe("rounded");
});
