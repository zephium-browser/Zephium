import { afterEach, expect, test, vi } from "vitest";
import { render } from "vitest-browser-svelte";
import ModePicker from "../components/appearance/ModePicker.svelte";

const prefs = vi.hoisted(() => ({
  value: "dark",
  set: vi.fn((_key: string, next: string) => {
    prefs.value = next;
  }),
}));
vi.mock("$domain/preferences", () => ({
  preferences: { value: () => prefs.value, set: prefs.set },
}));

const spec = {
  light: { bg: "#ffffff", fg: "#111111", accent: "#0055ff" },
  dark: { bg: "#111111", fg: "#eeeeee", accent: "#55aaff" },
};

afterEach(() => {
  document.documentElement.dir = "";
  prefs.value = "dark";
  prefs.set.mockClear();
});

async function group() {
  const screen = await render(ModePicker, { spec, contrast: 50, glass: false, tint: 0 });
  return screen.getByRole("radiogroup").element() as HTMLElement;
}

function press(target: HTMLElement, key: string) {
  target.dispatchEvent(new KeyboardEvent("keydown", { key, bubbles: true, cancelable: true }));
}

test("left-to-right arrows step in reading order", async () => {
  const target = await group();
  target.focus();
  press(target, "ArrowRight");
  expect(prefs.set).toHaveBeenLastCalledWith("appearance", "system");
  press(target, "ArrowDown");
  expect(prefs.set).toHaveBeenLastCalledWith("appearance", "light");
});

test("right-to-left sideways arrows step toward what they point at", async () => {
  document.documentElement.dir = "rtl";
  const target = await group();
  target.focus();
  // In RTL the row runs right to left, so Right is the previous choice.
  press(target, "ArrowRight");
  expect(prefs.set).toHaveBeenLastCalledWith("appearance", "light");
  press(target, "ArrowLeft");
  expect(prefs.set).toHaveBeenLastCalledWith("appearance", "dark");
});

test("right-to-left up and down keep their meaning", async () => {
  document.documentElement.dir = "rtl";
  const target = await group();
  target.focus();
  press(target, "ArrowDown");
  expect(prefs.set).toHaveBeenLastCalledWith("appearance", "system");
  press(target, "ArrowUp");
  expect(prefs.set).toHaveBeenLastCalledWith("appearance", "dark");
});
