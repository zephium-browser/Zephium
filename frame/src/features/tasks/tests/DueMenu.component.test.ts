import { expect, test } from "vitest";
import { page } from "vitest/browser";
import { render } from "vitest-browser-svelte";
import Host from "./DueMenuHost.svelte";

test("a due menu opened in a right-to-left layout reads that way", async () => {
  const root = document.documentElement;
  const previous = root.getAttribute("dir");
  root.dir = "rtl";
  try {
    const screen = await render(Host);
    await screen.getByRole("button", { name: "Due" }).click();
    await expect.element(page.getByRole("grid")).toBeVisible();
    const panel = document.querySelector<HTMLElement>(".due-menu");
    expect(panel).not.toBeNull();
    expect(getComputedStyle(panel!).direction).toBe("rtl");
  } finally {
    if (previous === null) root.removeAttribute("dir");
    else root.setAttribute("dir", previous);
  }
});

test.each([
  ["rtl", "2026-12-09", "2026-12-16"],
  ["ltr", "2026-12-11", "2026-12-18"],
])("the day arrows follow the %s grid", async (dir, right, down) => {
  const root = document.documentElement;
  const previous = root.getAttribute("dir");
  root.dir = dir;
  try {
    const screen = await render(Host);
    await screen.getByRole("button", { name: "Due" }).click();
    await expect.element(page.getByRole("grid")).toBeVisible();
    const grid = page.getByRole("grid").element();
    const cell = (day: string) => grid.querySelector<HTMLElement>(`[data-day="${day}"]`)!;
    await expect.poll(() => document.activeElement?.matches(".due-option")).toBe(true);
    const move = async (key: string, day: string) => {
      document.activeElement!.dispatchEvent(new KeyboardEvent("keydown", { key, bubbles: true }));
      await expect.poll(() => document.activeElement).toBe(cell(day));
    };
    cell("2026-12-10").focus();
    await move("ArrowRight", right);
    await move("ArrowDown", down);
    await move("ArrowLeft", "2026-12-17");
    await move("ArrowUp", "2026-12-10");
  } finally {
    if (previous === null) root.removeAttribute("dir");
    else root.setAttribute("dir", previous);
  }
});
