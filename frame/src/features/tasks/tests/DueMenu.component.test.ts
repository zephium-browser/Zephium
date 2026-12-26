import { expect, test, vi } from "vitest";
import { page, userEvent } from "vitest/browser";
import { render } from "vitest-browser-svelte";
import Host from "./DueMenuHost.svelte";

test("the time field commits once on Enter after composition ends", async () => {
  const onselect = vi.fn();
  const screen = await render(Host, { onselect });
  await screen.getByRole("button", { name: "Due" }).click();
  const time = page.getByRole("textbox");
  await time.fill("9:30");
  for (const composition of [{ isComposing: true }, { keyCode: 229 }]) {
    const enter = new KeyboardEvent("keydown", {
      key: "Enter",
      ...composition,
      bubbles: true,
      cancelable: true,
    });
    time.element().dispatchEvent(enter);
    expect(enter.defaultPrevented).toBe(false);
    expect(onselect).not.toHaveBeenCalled();
    await expect.element(time).toHaveFocus();
    await expect.element(page.getByRole("grid")).toBeVisible();
  }
  await userEvent.keyboard("{Enter}");
  await expect.element(page.getByRole("grid")).not.toBeInTheDocument();
  expect(onselect).toHaveBeenCalledTimes(1);
  expect(onselect).toHaveBeenCalledWith("2026-12-10", "09:30");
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
