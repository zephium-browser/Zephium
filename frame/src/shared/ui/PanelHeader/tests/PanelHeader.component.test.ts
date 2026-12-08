import "$styles/global.css";
import { expect, test, vi } from "vitest";
import { render } from "vitest-browser-svelte";
import { page, userEvent } from "vitest/browser";
import type { MenuEntry } from "$shared/ui/Menu";
import { overflowAllowed } from "../rules";
import PanelHeaderHost from "./PanelHeaderHost.svelte";

const item = (id: string): MenuEntry => ({ kind: "item", id, label: id });
const controls = () =>
  [...document.querySelectorAll<HTMLElement>(".ui-panel-actions button")].map((button) =>
    button.getAttribute("aria-label"),
  );
const tip = () => document.querySelector<HTMLElement>(".ui-tooltip:popover-open");

test("an overflow menu needs three real actions", () => {
  expect(overflowAllowed([item("a"), { kind: "separator" }, item("b")])).toBe(false);
  expect(overflowAllowed([item("a"), { kind: "heading", label: "x" }, item("b"), item("c")])).toBe(
    true,
  );
});

test("the title row keeps one primary action and close last; two extras stay hidden", async () => {
  await page.viewport(1200, 800);
  const warn = vi.spyOn(console, "warn").mockImplementation(() => {});
  await render(PanelHeaderHost, { more: [item("a"), item("b")] });
  expect(controls()).toEqual(["New task", "Close tool"]);
  expect(warn).toHaveBeenCalled();
  warn.mockRestore();
});

test("three actions earn the overflow menu, still at most three controls", async () => {
  await page.viewport(1200, 800);
  const onselect = vi.fn();
  const screen = await render(PanelHeaderHost, {
    more: [item("copy"), item("reveal"), item("delete")],
    onselect,
  });
  expect(controls()).toEqual(["New task", "More", "Close tool"]);
  await screen.getByRole("button", { name: "More" }).click();
  await screen.getByRole("menuitem", { name: "reveal" }).click();
  expect(onselect).toHaveBeenCalledWith("reveal");
});

test("back takes close's place at the end", async () => {
  await page.viewport(1200, 800);
  const onback = vi.fn();
  const screen = await render(PanelHeaderHost, { back: true, onback });
  expect(controls()).toEqual(["New task", "All notes"]);
  await screen.getByRole("button", { name: "All notes" }).click();
  expect(onback).toHaveBeenCalledOnce();
});

test("the title opens the views menu from the keyboard", async () => {
  await page.viewport(1200, 800);
  const onselect = vi.fn();
  const screen = await render(PanelHeaderHost, { onselect });
  // The title stays in the name, so what the eye reads is what a voice names.
  const views = screen.getByRole("button", { name: "Tasks, Show" });
  await expect.element(views).toHaveTextContent("Tasks");
  (views.element() as HTMLElement).focus();
  await userEvent.keyboard("{Enter}");
  await expect.element(screen.getByRole("menuitem", { name: "Today" })).toBeVisible();
  await userEvent.keyboard("{ArrowDown}{Enter}");
  expect(onselect).toHaveBeenCalled();
});

test("keyboard focus on an action shows its name and key", async () => {
  await page.viewport(1200, 800);
  const screen = await render(PanelHeaderHost);
  await screen.getByRole("searchbox", { name: "Search tasks" }).hover();
  await userEvent.keyboard("{Shift}");
  (screen.getByRole("button", { name: "New task" }).element() as HTMLElement).focus();
  await expect.poll(() => tip()?.textContent?.replace(/\s+/gu, " ").trim()).toBe("New task ⌘N");
});

test("Escape clears a filled field first and only then reaches the panel", async () => {
  await page.viewport(1200, 800);
  const onclose = vi.fn();
  const screen = await render(PanelHeaderHost, { onclose });
  const search = screen.getByRole("searchbox", { name: "Search tasks" });
  await search.fill("milk");
  await expect.element(screen.getByRole("button", { name: "Clear search" })).toBeVisible();
  await userEvent.keyboard("{Escape}");
  await expect.element(search).toHaveValue("");
  await expect.element(search).toHaveFocus();
  expect(onclose).not.toHaveBeenCalled();
  await userEvent.keyboard("{Escape}");
  expect(onclose).toHaveBeenCalledOnce();
});

test("the clear button empties the field and returns the caret", async () => {
  await page.viewport(1200, 800);
  const screen = await render(PanelHeaderHost);
  const search = screen.getByRole("searchbox", { name: "Search tasks" });
  await search.fill("bread");
  await screen.getByRole("button", { name: "Clear search" }).click();
  await expect.element(search).toHaveValue("");
  await expect.element(search).toHaveFocus();
});

test("reduced motion keeps the header's hover changes instant", async () => {
  await page.viewport(1200, 800);
  document.documentElement.dataset.reduceMotion = "true";
  try {
    await render(PanelHeaderHost);
    // The views menu arrives with the menus, a moment after the header.
    await expect.poll(() => document.querySelector(".ui-panel-views")).not.toBeNull();
    const views = document.querySelector<HTMLElement>(".ui-panel-views")!;
    const duration = getComputedStyle(views).transitionDuration;
    expect(duration.split(",").every((part) => parseFloat(part) < 0.001)).toBe(true);
  } finally {
    delete document.documentElement.dataset.reduceMotion;
  }
});
