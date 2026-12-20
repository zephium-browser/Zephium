import { expect, test, vi } from "vitest";
import { render } from "vitest-browser-svelte";
import Note from "../components/objects/Note.svelte";

test("a composing Escape stays in the note without closing the workspace", async () => {
  const write = vi.fn();
  const screen = await render(Note, {
    object: { kind: "note", id: "draft", markdown: "Original" },
    actions: { write },
  });
  await screen.getByRole("button").click();
  const field = screen.getByRole("textbox");
  await field.fill("Edited");
  const outer = vi.fn();
  window.addEventListener("keydown", outer);
  try {
    const escape = new KeyboardEvent("keydown", {
      key: "Escape",
      bubbles: true,
      cancelable: true,
      isComposing: true,
    });
    field.element().dispatchEvent(escape);
    expect(escape.defaultPrevented).toBe(false);
    expect(outer).not.toHaveBeenCalled();
    await expect.element(field).toHaveFocus();
    expect(write).not.toHaveBeenCalled();
    field.element().dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", bubbles: true }));
    expect(write).toHaveBeenCalledWith("draft", "Edited");
  } finally {
    window.removeEventListener("keydown", outer);
  }
});
