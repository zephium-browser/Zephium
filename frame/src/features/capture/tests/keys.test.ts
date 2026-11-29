import { expect, test } from "vitest";
import { captureKey, type KeyState } from "../lib/keys";

const key = (
  name: string,
  mods: Partial<Record<"shift" | "alt" | "meta" | "ctrl", boolean>> = {},
) => ({
  key: name,
  shiftKey: !!mods.shift,
  altKey: !!mods.alt,
  metaKey: !!mods.meta,
  ctrlKey: !!mods.ctrl,
});
const state = (patch: Partial<KeyState> = {}): KeyState => ({
  tokenAtCaret: false,
  picking: false,
  closes: true,
  mac: true,
  ...patch,
});

test("Enter adds, Command or Control Enter adds and stays, Shift Enter writes notes", () => {
  expect(captureKey(key("Enter"), state())).toEqual({ kind: "commit", keep: false });
  expect(captureKey(key("Enter", { meta: true }), state())).toEqual({ kind: "commit", keep: true });
  expect(captureKey(key("Enter", { ctrl: true }), state({ mac: false }))).toEqual({
    kind: "commit",
    keep: true,
  });
  // On a Mac, Control is not the modifier.
  expect(captureKey(key("Enter", { ctrl: true }), state())).toEqual({
    kind: "commit",
    keep: false,
  });
  expect(captureKey(key("Enter", { shift: true }), state())).toEqual({ kind: "notes" });
});

test("an open place list takes the arrows, Enter and Esc first", () => {
  const picking = state({ picking: true });
  expect(captureKey(key("ArrowDown"), picking)).toEqual({ kind: "move", by: 1 });
  expect(captureKey(key("ArrowUp"), picking)).toEqual({ kind: "move", by: -1 });
  expect(captureKey(key("Enter"), picking)).toEqual({ kind: "pick" });
  expect(captureKey(key("Enter", { meta: true }), picking)).toEqual({ kind: "commit", keep: true });
  expect(captureKey(key("Escape"), picking)).toEqual({ kind: "dismiss-picker" });
  expect(captureKey(key("ArrowDown"), state())).toBeNull();
  expect(captureKey(key("Escape"), state())).toEqual({ kind: "close" });
});

test("Backspace after a token un-tokenizes it; word deletion stays the system's", () => {
  const after = state({ tokenAtCaret: true });
  expect(captureKey(key("Backspace"), after)).toEqual({ kind: "untoken" });
  expect(captureKey(key("Backspace", { alt: true }), after)).toBeNull();
  expect(
    captureKey(key("Backspace", { ctrl: true }), state({ tokenAtCaret: true, mac: false })),
  ).toBeNull();
  expect(captureKey(key("Backspace", { meta: true }), after)).toBeNull();
  expect(captureKey(key("Backspace"), state())).toBeNull();
});

test("keys that finish a composition belong to the input method", () => {
  expect(captureKey({ ...key("Enter"), isComposing: true }, state())).toBeNull();
  expect(captureKey({ ...key("Enter"), keyCode: 229 }, state())).toBeNull();
  expect(captureKey(key("a"), state())).toBeNull();
  expect(captureKey(key("Tab"), state())).toBeNull();
});
