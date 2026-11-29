import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { cleanup, render } from "vitest-browser-svelte";
import { page, userEvent } from "vitest/browser";
import { flushSync } from "svelte";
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

beforeEach(async () => {
  native.raise.mockClear();
  await page.viewport(1200, 800);
});

afterEach(async () => {
  tools.close();
  await cleanup();
  delete document.documentElement.dataset.reduceMotion;
});

test("each tool opens beside the column at the width it reads well at, and swaps in place", async () => {
  await render(ToolPanelHost);
  tools.open("history");
  await expect.poll(() => panel()).not.toBeNull();
  const box = panel()!;
  await settled();
  expect(box.getBoundingClientRect().left).toBe(248);
  expect(width()).toBe(360);
  expect(box.getAttribute("aria-label")).toBe("Tool");

  tools.open("tasks");
  await expect.poll(() => box.dataset.tool).toBe("tasks");
  await settled();
  expect(panel()).toBe(box);
  expect(width()).toBe(400);
});

test("a narrow window keeps part of the main view in sight", async () => {
  await page.viewport(700, 600);
  await render(ToolPanelHost);
  tools.open("history");
  await expect.poll(() => panel()).not.toBeNull();
  await settled();
  // 700 − 248 − 8 of room, of which 160 stays the page's.
  expect(width()).toBe(284);
});

test("Time grows into a sheet over the main view, and Escape folds it before it closes", async () => {
  await render(ToolPanelHost);
  tools.open("time");
  await expect.poll(() => panel()).not.toBeNull();
  await settled();
  expect(width()).toBe(360);
  panel()!.focus();
  await userEvent.keyboard("{Meta>}{Enter}{/Meta}");
  await expect.poll(() => tools.isExpanded()).toBe(true);
  await settled();
  expect(panel()!.dataset.sheet).toBe("true");
  expect(width()).toBe(1200 - 248 - 8);

  panel()!.focus();
  await userEvent.keyboard("{Escape}");
  expect(tools.isExpanded()).toBe(false);
  expect(tools.activeTool()).toBe("time");
  await userEvent.keyboard("{Escape}");
  expect(tools.activeTool()).toBeNull();
});

test("only Time and History become a sheet", async () => {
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

test("one Escape closes the panel even where its empty field handles Escape itself", async () => {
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

test("an open menu inside the panel takes Escape first", async () => {
  await render(ToolPanelHost, { menuOpen: true });
  tools.open("history");
  await expect.poll(() => panel()).not.toBeNull();
  panel()!.focus();
  await userEvent.keyboard("{Escape}");
  expect(tools.activeTool()).toBe("history");
});

test("Escape typed in a field outside the panel is that field's", async () => {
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

test("the first press beside the panel only closes it", async () => {
  await render(ToolPanelHost);
  const behind = document.querySelector<HTMLButtonElement>(".behind")!;
  const pressed = vi.fn();
  behind.addEventListener("click", pressed);
  document.addEventListener("pointerdown", pressed);
  try {
    tools.open("history");
    await expect.poll(() => panel()).not.toBeNull();
    await page.elementLocator(document.body).click({ position: { x: 1010, y: 48 } });
    expect(tools.activeTool()).toBeNull();
    expect(pressed).not.toHaveBeenCalled();
  } finally {
    document.removeEventListener("pointerdown", pressed);
  }
});

test("a press Windows' input shield took beside the raised panel closes it", async () => {
  await render(ToolPanelHost);
  tools.open("history");
  await expect.poll(() => panel()).not.toBeNull();
  window.dispatchEvent(new CustomEvent(OUTSIDE_POINTER_DOWN, { detail: "tool_panel" }));
  expect(tools.activeTool()).toBeNull();
});

test("over a page, the chrome is raised for the panel's rectangle and lowered once it has left", async () => {
  await render(ToolPanelHost, { overPage: true });
  tools.open("history");
  await expect.poll(() => native.raise.mock.calls.length).toBe(1);
  expect(native.raise).toHaveBeenLastCalledWith(
    { x: 248, y: 8, width: 360, height: 784 },
    "tool_panel",
  );
  tools.open("time", { expanded: true });
  await expect
    .poll(() => native.raise.mock.calls.at(-1))
    .toEqual([{ x: 248, y: 8, width: 944, height: 784 }, "sheet"]);
  tools.close();
  await expect.poll(() => native.raise.mock.calls.at(-1)).toEqual([null, "sheet"]);
  expect(native.raise.mock.calls.filter(([rect]) => rect === null)).toHaveLength(2);
});

test("over the chrome's own surfaces nothing is raised", async () => {
  await render(ToolPanelHost);
  tools.open("history");
  await expect.poll(() => panel()).not.toBeNull();
  await new Promise((resolve) => requestAnimationFrame(() => requestAnimationFrame(resolve)));
  await new Promise((resolve) => setTimeout(resolve, 50));
  expect(native.raise).not.toHaveBeenCalled();
});

test("with reduced motion the panel leaves at once", async () => {
  document.documentElement.dataset.reduceMotion = "true";
  await render(ToolPanelHost);
  tools.open("history");
  await expect.poll(() => panel()).not.toBeNull();
  flushSync(() => tools.close());
  expect(panel()).toBeNull();
});

test("without reduced motion the panel plays out its leaving first", async () => {
  if (matchMedia("(prefers-reduced-motion: reduce)").matches) return;
  await render(ToolPanelHost);
  tools.open("history");
  await expect.poll(() => panel()).not.toBeNull();
  flushSync(() => tools.close());
  expect(panel()?.dataset.leaving).toBe("true");
  expect(panel()!.inert).toBe(true);
  await expect.poll(() => panel()).toBeNull();
});

test("while a chooser holds the full column out, the panel waits hidden and comes back", async () => {
  const { expandBriefly } = await import("$session/sidebar-mode.svelte");
  const screen = await render(ToolPanelHost, { overPage: true });
  tools.open("history");
  const field = screen.getByRole("textbox", { name: "history field" });
  await expect.element(field).toHaveFocus();
  await expect.poll(() => native.raise.mock.calls.length).toBe(1);
  const box = panel()!;
  const restore = expandBriefly({ fullColumn: true });
  await expect.poll(() => box.hidden).toBe(true);
  expect(box.inert).toBe(true);
  await expect.poll(() => native.raise.mock.calls.at(-1)).toEqual([null, "tool_panel"]);
  restore();
  await expect.poll(() => box.hidden).toBe(false);
  expect(panel()).toBe(box);
  expect(tools.activeTool()).toBe("history");
  await expect
    .poll(() => native.raise.mock.calls.at(-1))
    .toEqual([{ x: 248, y: 8, width: 360, height: 784 }, "tool_panel"]);
});
