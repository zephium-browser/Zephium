import { expect, test } from "vitest";
import { page } from "vitest/browser";
import { render } from "vitest-browser-svelte";
import Host from "./DueMenuHost.svelte";

test("a due menu opened in a right-to-left layout reads that way", async () => {
  const root = document.documentElement;
  root.dir = "rtl";
  try {
    const screen = await render(Host);
    await screen.getByRole("button", { name: "Due" }).click();
    await expect.element(page.getByRole("grid")).toBeVisible();
    const panel = document.querySelector<HTMLElement>(".due-menu");
    expect(panel).not.toBeNull();
    expect(getComputedStyle(panel!).direction).toBe("rtl");
  } finally {
    root.dir = "";
  }
});

test("the day arrows follow the right-to-left grid", async () => {
  const root = document.documentElement;
  root.dir = "rtl";
  try {
    const screen = await render(Host);
    await screen.getByRole("button", { name: "Due" }).click();
    await expect.element(page.getByRole("grid")).toBeVisible();
    const grid = page.getByRole("grid").element();
    const cell = (day: string) => grid.querySelector<HTMLElement>(`[data-day="${day}"]`)!;
    await expect.poll(() => document.activeElement?.matches(".due-option")).toBe(true);
    const press = (key: string) => {
      document.activeElement!.dispatchEvent(new KeyboardEvent("keydown", { key, bubbles: true }));
    };
    cell("2026-12-10").focus();
    press("ArrowRight");
    await expect.poll(() => document.activeElement).toBe(cell("2026-12-09"));
    press("ArrowDown");
    await expect.poll(() => document.activeElement).toBe(cell("2026-12-16"));
  } finally {
    root.dir = "";
  }
});
