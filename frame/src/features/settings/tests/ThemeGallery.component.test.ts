import { afterEach, expect, test, vi } from "vitest";
import { render } from "vitest-browser-svelte";
import { page } from "vitest/browser";
import ThemeGallery from "../components/appearance/ThemeGallery.svelte";
import type { ThemeEditor } from "../lib/theme-editor.svelte";

function fakeEditor(selected: string) {
  const choose = vi.fn();
  const editor = { selected, custom: null, choose } as unknown as ThemeEditor;
  return { editor, choose };
}

function press(target: HTMLElement, key: string) {
  target.dispatchEvent(new KeyboardEvent("keydown", { key, bubbles: true, cancelable: true }));
}

afterEach(() => {
  document.documentElement.dir = "";
});

// The gallery wraps to one column in a narrow window; there the row axis is
// the only axis, and up and down still mean the order the cards are read in,
// whichever way the text runs.
test("right-to-left up and down keep their meaning in a one-column gallery", async () => {
  await page.viewport(150, 800);
  document.documentElement.dir = "rtl";
  const { editor, choose } = fakeEditor("nord");
  const screen = await render(ThemeGallery, { editor, mode: "dark" });
  const grid = screen.getByRole("radiogroup").element() as HTMLElement;
  press(grid, "ArrowDown");
  expect(choose).toHaveBeenLastCalledWith("catppuccin");
  press(grid, "ArrowUp");
  expect(choose).toHaveBeenLastCalledWith("sand");
});

test("right-to-left sideways arrows step toward what they point at", async () => {
  await page.viewport(150, 800);
  document.documentElement.dir = "rtl";
  const { editor, choose } = fakeEditor("nord");
  const screen = await render(ThemeGallery, { editor, mode: "dark" });
  const grid = screen.getByRole("radiogroup").element() as HTMLElement;
  press(grid, "ArrowRight");
  expect(choose).toHaveBeenLastCalledWith("sand");
  press(grid, "ArrowLeft");
  expect(choose).toHaveBeenLastCalledWith("catppuccin");
});
