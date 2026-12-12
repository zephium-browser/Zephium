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
