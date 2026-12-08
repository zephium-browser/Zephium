import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { cleanup, render } from "vitest-browser-svelte";
import { page, userEvent } from "vitest/browser";
import "$styles/global.css";
import * as tools from "$session/tools.svelte";
import { OUTSIDE_POINTER_DOWN } from "$session/chrome-raise";
import ToolPanelHost from "./ToolPanelHost.svelte";

const native = vi.hoisted(() => ({
  raise: vi.fn(async (_rect: unknown, _purpose: string) => true),
}));

vi.mock("$shared/ipc/bindings", async () => {
  const { mockBindings } = await import("$shared/testing/bindings");
  return mockBindings({
    chromeRaise: native.raise,
    sidebarSetWidth: async () => {},
    sidebarSetHidden: async () => {},
    sidebarPeek: async () => {},
  } as never);
});

const panel = () => document.querySelector<HTMLElement>(".tool-panel");
const width = () => panel()!.getBoundingClientRect().width;
const settled = () =>
  Promise.all(document.getAnimations().map((animation) => animation.finished.catch(() => {})));
const frames = () =>
  new Promise((resolve) => requestAnimationFrame(() => requestAnimationFrame(resolve)));

beforeEach(async () => {
  native.raise.mockClear();
  await page.viewport(1200, 800);
});

afterEach(async () => {
  tools.close();
  await cleanup();
  delete document.documentElement.dataset.reduceMotion;
});

test("a tool takes the sidebar's place beside the toolbar, and swaps in place", async () => {
  await render(ToolPanelHost);
  tools.open("history");
  await expect.poll(() => panel()).not.toBeNull();
  const box = panel()!;
  await settled();
  expect(box.getBoundingClientRect().left).toBe(48);
  expect(width()).toBe(400);
  expect(box.getAttribute("aria-label")).toBe("Tool");

  tools.open("tasks");
  await expect.poll(() => box.dataset.tool).toBe("tasks");
  expect(panel()).toBe(box);
});

test("the page beside an open tool takes its first press, and the tool stays", async () => {
  await render(ToolPanelHost);
  const behind = document.querySelector<HTMLButtonElement>(".behind")!;
  const pressed = vi.fn();
  behind.addEventListener("click", pressed);
  tools.open("history");
  await expect.poll(() => panel()).not.toBeNull();
  await userEvent.click(behind);
  expect(pressed).toHaveBeenCalledTimes(1);
  expect(tools.activeTool()).toBe("history");
});

test("Time grows into a sheet over the main view, and Escape folds it before it closes", async () => {
  await render(ToolPanelHost);
  tools.open("time");
  await expect.poll(() => panel()).not.toBeNull();
  panel()!.focus();
  await userEvent.keyboard("{Meta>}{Enter}{/Meta}");
  await expect.poll(() => tools.isExpanded()).toBe(true);
  await settled();
  expect(panel()!.dataset.sheet).toBe("true");
  expect(panel()!.getBoundingClientRect().left).toBe(48);
  expect(width()).toBe(1200 - 48 - 8);

  panel()!.focus();
  await userEvent.keyboard("{Escape}");
  expect(tools.isExpanded()).toBe(false);
  expect(tools.activeTool()).toBe("time");
  await userEvent.keyboard("{Escape}");
  expect(tools.activeTool()).toBeNull();
});

test("a tool with nothing to spread stays in its place", async () => {
  await render(ToolPanelHost);
  tools.open("bookmarks");
  await expect.poll(() => panel()).not.toBeNull();
  panel()!.focus();
  await userEvent.keyboard("{Meta>}{Enter}{/Meta}");
  expect(tools.isExpanded()).toBe(false);
  expect(panel()!.dataset.sheet).toBeUndefined();
});

test("focus goes to the tool's first control, and back to what opened it on close", async () => {
  const screen = await render(ToolPanelHost);
  const opener = document.querySelector<HTMLButtonElement>(".opener")!;
  opener.focus();
  tools.open("history", { opener });
  await expect.element(screen.getByRole("textbox", { name: "history field" })).toHaveFocus();
  // A swap keeps the first opener as the one focus returns to.
  tools.open("bookmarks");
  await expect.element(screen.getByRole("textbox", { name: "bookmarks field" })).toHaveFocus();

  await userEvent.keyboard("{Escape}");
  expect(tools.activeTool()).toBeNull();
  await expect.poll(() => panel()).toBeNull();
  await expect.poll(() => document.activeElement).toBe(opener);
});

test("an opener drawn again as the sidebar unfolds still gets focus back", async () => {
  const screen = await render(ToolPanelHost);
  const opener = document.querySelector<HTMLButtonElement>(".opener")!;
  opener.focus();
  tools.open("history", { opener });
  await expect.element(screen.getByRole("textbox", { name: "history field" })).toHaveFocus();
  const again = opener.cloneNode(true) as HTMLButtonElement;
  opener.replaceWith(again);
  await userEvent.keyboard("{Escape}");
  await expect.poll(() => document.activeElement).toBe(again);
});

test("one Escape closes the tool even where its empty field handles Escape itself", async () => {
  const screen = await render(ToolPanelHost, { fieldTakesEscape: true });
  const opener = document.querySelector<HTMLButtonElement>(".opener")!;
  opener.focus();
  tools.open("tasks", { opener });
  await expect.element(screen.getByRole("textbox", { name: "tasks field" })).toHaveFocus();
  await userEvent.keyboard("{Escape}");
  expect(tools.activeTool()).toBeNull();
  await expect.poll(() => document.activeElement).toBe(opener);
});

test("Escape in a field with text leaves the text first", async () => {
  const screen = await render(ToolPanelHost);
  tools.open("history");
  const field = screen.getByRole("textbox", { name: "history field" });
  await expect.element(field).toHaveFocus();
  await userEvent.keyboard("news");
  await userEvent.keyboard("{Escape}");
  expect(document.activeElement).not.toBeInstanceOf(HTMLInputElement);
  expect(tools.activeTool()).toBe("history");
  await userEvent.keyboard("{Escape}");
  expect(tools.activeTool()).toBeNull();
});

test("an open menu inside the tool takes Escape first", async () => {
  await render(ToolPanelHost, { menuOpen: true });
  tools.open("history");
  await expect.poll(() => panel()).not.toBeNull();
  panel()!.focus();
  await userEvent.keyboard("{Escape}");
  expect(tools.activeTool()).toBe("history");
});

test("Escape typed in a field outside the tool is that field's", async () => {
  const screen = await render(ToolPanelHost);
  const field = document.createElement("input");
  document.body.append(field);
  try {
    tools.open("history");
    await expect.element(screen.getByRole("textbox", { name: "history field" })).toHaveFocus();
    field.focus();
    await userEvent.keyboard("{Escape}");
    expect(tools.activeTool()).toBe("history");
  } finally {
    field.remove();
  }
});

test("in its place a tool raises nothing; grown over a page the chrome rises for the sheet", async () => {
  await render(ToolPanelHost, { overPage: true });
  tools.open("history");
  await expect.poll(() => panel()).not.toBeNull();
  await frames();
  expect(native.raise).not.toHaveBeenCalled();
  tools.open("time", { expanded: true });
  await expect
    .poll(() => native.raise.mock.calls.at(-1))
    .toEqual([{ x: 48, y: 8, width: 1144, height: 784 }, "sheet"]);
  tools.fold();
  await expect.poll(() => native.raise.mock.calls.at(-1)).toEqual([null, "sheet"]);
});

test("a grown sheet starts below the sidebar's own row, clear of the lights", async () => {
  await render(ToolPanelHost, { overPage: true, headed: 40 });
  tools.open("time", { expanded: true });
  await expect.poll(() => panel()?.dataset.sheet).toBe("true");
  await settled();
  expect(panel()!.getBoundingClientRect().top).toBe(40);
  await expect
    .poll(() => native.raise.mock.calls.at(-1))
    .toEqual([{ x: 48, y: 40, width: 1144, height: 752 }, "sheet"]);
  tools.fold();
});

test("a press Windows' input shield took beside the raised sheet folds it back", async () => {
  await render(ToolPanelHost, { overPage: true });
  tools.open("time", { expanded: true });
  await expect.poll(() => panel()?.dataset.sheet).toBe("true");
  window.dispatchEvent(new CustomEvent(OUTSIDE_POINTER_DOWN, { detail: "sheet" }));
  expect(tools.isExpanded()).toBe(false);
  expect(tools.activeTool()).toBe("time");
});

test("while a chooser holds the full column out, the tool waits hidden and comes back", async () => {
  const { expandBriefly } = await import("$session/sidebar-mode.svelte");
  const screen = await render(ToolPanelHost);
  tools.open("history");
  const field = screen.getByRole("textbox", { name: "history field" });
  await expect.element(field).toHaveFocus();
  const box = panel()!;
  const restore = expandBriefly({ fullColumn: true });
  await expect.poll(() => box.inert).toBe(true);
  expect(box.closest(".tool-slot")?.hasAttribute("hidden")).toBe(true);
  restore();
  await expect.poll(() => box.inert).toBe(false);
  expect(panel()).toBe(box);
  expect(tools.activeTool()).toBe("history");
});
