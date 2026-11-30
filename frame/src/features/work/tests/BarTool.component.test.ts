import "$styles/global.css";
import { afterEach, expect, test } from "vitest";
import { render } from "vitest-browser-svelte";
import { userEvent } from "vitest/browser";
import BarToolStage from "./BarToolStage.svelte";

afterEach(() => {
  delete document.documentElement.dataset.reduceMotion;
});

const panel = () => document.querySelector<HTMLElement>(".work-popover");

test("a closing panel leaves the tree at once and paints nothing after its exit", async () => {
  const screen = await render(BarToolStage);
  await screen.getByRole("button", { name: "Attach", exact: true }).click();
  await expect.element(screen.getByRole("searchbox", { name: "Search tabs" })).toBeVisible();
  expect(panel()?.inert).toBe(false);
  await userEvent.keyboard("{Escape}");
  const closing = panel()!;
  expect(closing.dataset.state).toBe("closed");
  expect(closing.inert).toBe(true);
  expect(closing.textContent).not.toContain("not their contents");
  await Promise.all(closing.getAnimations().map((animation) => animation.finished));
  expect(!closing.isConnected || getComputedStyle(closing).visibility === "hidden").toBe(true);
  await expect.poll(panel).toBeNull();
  await screen.unmount();
});

test("with reduced motion a closed panel is gone within a frame", async () => {
  document.documentElement.dataset.reduceMotion = "true";
  const screen = await render(BarToolStage);
  await screen.getByRole("button", { name: "Attach", exact: true }).click();
  await expect.element(screen.getByRole("searchbox", { name: "Search tabs" })).toBeVisible();
  await userEvent.keyboard("{Escape}");
  expect(panel() === null || panel()!.inert).toBe(true);
  await expect.poll(panel, { timeout: 100 }).toBeNull();
  await screen.unmount();
});
