import { beforeEach, expect, test, vi } from "vitest";
import { render } from "vitest-browser-svelte";
import type { PreferenceFixture } from "$shared/testing/preferences.svelte";
import { preferences } from "$domain/preferences";
import FontPicker from "../components/appearance/FontPicker.svelte";

const native = vi.hoisted(() => ({ state: null as unknown as PreferenceFixture }));
vi.mock("$domain/preferences", async () => {
  const { PreferenceFixture } = await import("$shared/testing/preferences.svelte");
  native.state = new PreferenceFixture();
  return { preferences: native.state };
});

beforeEach(() => {
  native.state.reset();
  native.state.values["ui.font"] = "system";
  vi.spyOn(preferences, "set").mockClear();
});

// In a right-to-left layout only the sideways arrows swap: down still moves
// to the next face and up to the previous one, as a native radio group does.
test.each([
  ["ltr", "ArrowDown", "rounded"],
  ["ltr", "ArrowUp", "mono"],
  ["rtl", "ArrowDown", "rounded"],
  ["rtl", "ArrowUp", "mono"],
  ["rtl", "ArrowRight", "mono"],
  ["rtl", "ArrowLeft", "rounded"],
] as const)("%s: %s picks %s", async (direction, key, chosen) => {
  const screen = await render(FontPicker);
  screen.container.dir = direction;
  await screen
    .getByRole("radiogroup", { name: "Interface font" })
    .element()
    .dispatchEvent(new KeyboardEvent("keydown", { key, bubbles: true }));
  expect(preferences.set).toHaveBeenCalledWith("ui.font", chosen);
});
