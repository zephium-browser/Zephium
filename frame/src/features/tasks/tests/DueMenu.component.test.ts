import { expect, test } from "vitest";
import { page } from "vitest/browser";
import { render } from "vitest-browser-svelte";
import { applyLanguage } from "$shared/lib/locale.svelte";
import Host from "./DueMenuHost.svelte";

test("the open calendar changes language without changing the selected day", async () => {
  const picked: string[] = [];
  const screen = await render(Host, {
    onselect: (day: string | null) => {
      if (day) picked.push(day);
    },
  });
  try {
    await screen.getByRole("button", { name: "Due" }).click();
    await expect.element(page.getByRole("grid", { name: "December 2026" })).toBeVisible();
    await applyLanguage("fr");
    await expect.element(page.getByRole("grid", { name: "décembre 2026" })).toBeVisible();
    await page.getByRole("button", { name: "jeudi 10 décembre 2026" }).click();
    expect(picked).toEqual(["2026-12-10"]);
  } finally {
    await applyLanguage("en");
    await screen.unmount();
  }
});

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
