import { expect, test, vi } from "vitest";
import { render } from "vitest-browser-svelte";
import "$styles/global.css";
import { hiding } from "$domain/blocker";
import HidingBar from "../components/HidingBar.svelte";

vi.mock("$domain/blocker", () => ({
  hiding: {
    isActive: () => true,
    added: () => [],
    isSaving: () => false,
    undo: vi.fn(),
    finish: vi.fn(),
  },
}));
vi.mock("$domain/tabs", () => ({
  tabs: { activeId: () => "tab", activeTab: () => ({ url: "https://meet.example/" }) },
}));

test("the bar sits flush with the column's edges, which the window already insets", async () => {
  const screen = await render(HidingBar);
  const bar = screen.getByRole("status");
  await expect.element(bar).toBeVisible();
  const edges = bar.element().getBoundingClientRect();
  const column = screen.container.getBoundingClientRect();
  expect(edges.left).toBe(column.left);
  expect(edges.right).toBe(column.right);
});

test("Escape an input method is composing stays with it", async () => {
  const finish = vi.mocked(hiding.finish);
  finish.mockClear();
  const screen = await render(HidingBar);
  const press = (init: KeyboardEventInit) => {
    const event = new KeyboardEvent("keydown", { bubbles: true, cancelable: true, ...init });
    screen.container.dispatchEvent(event);
    return event;
  };

  expect(press({ key: "Escape", isComposing: true }).defaultPrevented).toBe(false);
  expect(finish).not.toHaveBeenCalled();

  expect(press({ key: "Escape" }).defaultPrevented).toBe(true);
  expect(finish).toHaveBeenCalledOnce();
});

test("Undo leaves native text-field editing shortcuts alone", async () => {
  const undo = vi.mocked(hiding.undo);
  undo.mockClear();
  const screen = await render(HidingBar);
  const press = (target: Element) => {
    const event = new KeyboardEvent("keydown", {
      key: "z",
      ctrlKey: true,
      bubbles: true,
      cancelable: true,
    });
    target.dispatchEvent(event);
    return event;
  };
  const editable = document.createElement("div");
  editable.contentEditable = "true";
  const nonEditable = document.createElement("span");
  nonEditable.contentEditable = "false";
  editable.append(nonEditable);
  const fields = [document.createElement("input"), document.createElement("textarea"), editable];

  for (const field of fields) {
    screen.container.append(field);
    expect(press(field).defaultPrevented).toBe(false);
    field.remove();
  }
  expect(undo).not.toHaveBeenCalled();

  screen.container.append(editable);
  expect(press(nonEditable).defaultPrevented).toBe(true);
  expect(undo).toHaveBeenCalledOnce();
  editable.remove();

  expect(press(screen.container).defaultPrevented).toBe(true);
  expect(undo).toHaveBeenCalledTimes(2);
});

test("Caps Lock preserves Undo without intercepting Redo", async () => {
  const undo = vi.mocked(hiding.undo);
  undo.mockClear();
  const screen = await render(HidingBar);
  for (const modifier of [{ ctrlKey: true }, { metaKey: true }]) {
    for (const shiftKey of [true, false]) {
      const event = new KeyboardEvent("keydown", {
        key: "Z",
        ...modifier,
        shiftKey,
        bubbles: true,
        cancelable: true,
      });
      screen.container.dispatchEvent(event);
      expect(event.defaultPrevented).toBe(!shiftKey);
    }
  }
  expect(undo).toHaveBeenCalledTimes(2);
});

test("the in-app reduce-motion switch stills the bar", async () => {
  const screen = await render(HidingBar);
  const bar = screen.getByRole("status").element();
  expect(getComputedStyle(bar).animationName).not.toBe("none");
  document.documentElement.dataset.reduceMotion = "true";
  try {
    expect(getComputedStyle(bar).animationName).toBe("none");
  } finally {
    delete document.documentElement.dataset.reduceMotion;
  }
});
