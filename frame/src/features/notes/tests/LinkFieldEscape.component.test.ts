import { expect, test, vi } from "vitest";
import { page, userEvent } from "vitest/browser";
import { render } from "vitest-browser-svelte";
import NoteEditor from "../components/editor/NoteEditor.svelte";

const press = (element: Element, init: KeyboardEventInit) =>
  element.dispatchEvent(
    new KeyboardEvent("keydown", { key: "Escape", bubbles: true, cancelable: true, ...init }),
  );

test("a composing Escape leaves the link field open", async () => {
  const screen = await render(NoteEditor, {
    source: "# Draft\n\nSee the desk",
    editable: true,
    onchange: vi.fn(),
    onopenlink: vi.fn(),
    onopennote: vi.fn(),
    resolve: async () => ({}),
    find: async () => [],
  });
  const text = screen.getByRole("textbox", { name: "Note" });
  await text.click();
  await userEvent.keyboard("{Shift>}{ArrowLeft}{/Shift}");
  await screen.getByRole("button", { name: "Link" }).click();

  const field = page.getByRole("textbox", { name: "Link" });
  await expect.element(field).toBeVisible();
  await userEvent.keyboard("example.com");

  for (const composition of [{ isComposing: true }, { keyCode: 229 }]) {
    press(field.element(), composition);
    await expect.element(field).toBeVisible();
    await expect.element(field).toHaveValue("example.com");
  }

  press(field.element(), {});
  await expect.element(field).not.toBeInTheDocument();
});
