import { expect, test } from "vitest";
import { inboxKey } from "../lib/keyboard";

const press = (
  key: string,
  extra: Partial<KeyboardEvent> = {},
  target: EventTarget | null = null,
) =>
  ({
    key,
    metaKey: false,
    ctrlKey: false,
    altKey: false,
    shiftKey: false,
    isComposing: false,
    keyCode: 0,
    target,
    ...extra,
  }) as KeyboardEvent;

test("list keys move, open, answer and select", () => {
  expect(inboxKey(press("j"), true)).toEqual({ kind: "move", by: 1 });
  expect(inboxKey(press("ArrowUp"), true)).toEqual({ kind: "move", by: -1 });
  expect(inboxKey(press("Enter"), true)).toEqual({ kind: "open" });
  expect(inboxKey(press("2"), true)).toEqual({ kind: "option", index: 1 });
  expect(inboxKey(press("5"), true)).toBeNull();
  expect(inboxKey(press("e"), true)).toEqual({ kind: "dismiss" });
  expect(inboxKey(press(" ", { shiftKey: true }), true)).toEqual({ kind: "select", range: true });
  expect(inboxKey(press("x"), true)).toEqual({ kind: "capture", action: "done" });
  expect(inboxKey(press("Backspace"), true)).toEqual({ kind: "capture", action: "delete" });
  expect(inboxKey(press("/"), true)).toEqual({ kind: "line" });
});

test("the command key is ⌘ on macOS and Ctrl on Windows", () => {
  expect(inboxKey(press("Enter", { metaKey: true }), true)).toEqual({ kind: "recommended" });
  expect(inboxKey(press("Enter", { ctrlKey: true }), false)).toEqual({ kind: "recommended" });
  expect(inboxKey(press("Enter", { ctrlKey: true }), true)).toBeNull();
  expect(inboxKey(press("z", { ctrlKey: true }), false)).toEqual({ kind: "undo" });
  expect(inboxKey(press("a", { metaKey: true }), true)).toEqual({ kind: "select_section" });
});

test("typing, composing, Alt and a button's own keys are left alone", () => {
  // What the list sees of an event's target: where it sits.
  const inside = (selector: string) =>
    ({ closest: (query: string) => (query.includes(selector) ? {} : null) }) as unknown as Element;
  const input = inside("input");
  const button = inside("button");
  expect(inboxKey(press("j", {}, input), true)).toBeNull();
  expect(inboxKey(press("j", { isComposing: true }), true)).toBeNull();
  expect(inboxKey(press("j", { altKey: true }), true)).toBeNull();
  expect(inboxKey(press("Enter", {}, button), true)).toBeNull();
  expect(inboxKey(press(" ", {}, button), true)).toBeNull();
  expect(inboxKey(press("j", {}, button), true)).toEqual({ kind: "move", by: 1 });
});
