import { describe, expect, test } from "vitest";
import type { AddressCompletion } from "$shared/ipc/bindings";
import {
  createCompletionGate,
  isAcceptRight,
  isForwardInsertion,
  resolveCompletion,
  shouldRequestCompletion,
} from "../lib/autocomplete";

const instagram: AddressCompletion = {
  kind: "url",
  completion_text: "instagram.com",
  suffix: "tagram.com",
  target: "https://instagram.com",
};

describe("address completion helpers", () => {
  test("a completion must extend exactly what is still typed", () => {
    expect(resolveCompletion("ins", instagram)).toEqual(instagram);
    expect(resolveCompletion("insta", instagram)).toBeNull();
    expect(resolveCompletion("ins", { ...instagram, suffix: "" })).toBeNull();
    expect(resolveCompletion("ins", { ...instagram, completion_text: "instagram.org" })).toBeNull();
    expect(resolveCompletion("i", instagram)).toBeNull();
    expect(resolveCompletion("ins ", instagram)).toBeNull();
    expect(resolveCompletion("ins", null)).toBeNull();
  });

  test("only clean non-empty prefixes ask for suggestions", () => {
    expect(shouldRequestCompletion("in")).toBe(true);
    expect(shouldRequestCompletion("ins")).toBe(true);
    expect(shouldRequestCompletion("i")).toBe(false);
    expect(shouldRequestCompletion("")).toBe(false);
    expect(shouldRequestCompletion(" ins")).toBe(false);
    expect(shouldRequestCompletion("ins ")).toBe(false);
  });

  test("only forward insertion at the end triggers", () => {
    expect(isForwardInsertion("insertText", "in", "ins", 3)).toBe(true);
    expect(isForwardInsertion("insertText", "in", "ins", 2)).toBe(false);
    expect(isForwardInsertion("insertText", "in", "ins", 3, 2)).toBe(false);
    expect(isForwardInsertion("insertText", "ins", "in", 2)).toBe(false);
    expect(isForwardInsertion("deleteContentBackward", "ins", "in", 2)).toBe(false);
    expect(isForwardInsertion("insertFromPaste", "in", "instagram.com", 13)).toBe(false);
    expect(isForwardInsertion("historyUndo", "in", "ins", 3)).toBe(false);
    expect(isForwardInsertion("insertText", "https://old.example", "i", 1)).toBe(false);
  });

  test("an out-of-order answer for an older prefix is ignored", () => {
    const gate = createCompletionGate();
    const older = gate.begin("in");
    const newer = gate.begin("insta");
    expect(gate.accept(older, "insta", instagram)).toBeUndefined();
    const typed = resolveCompletion("insta", instagram);
    expect(typed).toBeNull();
    // The newest ticket is accepted and yields a current "no suggestion".
    expect(gate.accept(newer, "insta", instagram)).toBeNull();
    expect(
      gate.accept(newer, "insta", {
        ...instagram,
        completion_text: "instagram.com",
        suffix: "gram.com",
      }),
    ).toEqual({
      ...instagram,
      suffix: "gram.com",
    });
  });

  test("dismissing or editing retires every in-flight request", () => {
    const gate = createCompletionGate();
    const ticket = gate.begin("ins");
    expect(gate.isCurrent(ticket)).toBe(true);
    gate.cancel();
    expect(gate.isCurrent(ticket)).toBe(false);
    expect(gate.accept(ticket, "ins", instagram)).toBeUndefined();
  });

  test("ArrowRight accepts only at a collapsed end caret without modifiers", () => {
    const none = { shiftKey: false, altKey: false, ctrlKey: false, metaKey: false };
    expect(isAcceptRight("ArrowRight", none, 3, 3, 3)).toBe(true);
    expect(isAcceptRight("ArrowRight", none, 2, 2, 3)).toBe(false);
    expect(isAcceptRight("ArrowRight", none, 2, 3, 3)).toBe(false);
    expect(isAcceptRight("ArrowRight", { ...none, shiftKey: true }, 3, 3, 3)).toBe(false);
    expect(isAcceptRight("ArrowLeft", none, 3, 3, 3)).toBe(false);
  });
});
