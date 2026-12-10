import { expect, test, vi } from "vitest";
import { page, userEvent } from "vitest/browser";
import { render } from "vitest-browser-svelte";
import type { NoteSummary } from "$domain/notes";
import NoteEditor from "../components/editor/NoteEditor.svelte";

const summary = (id: string, title: string): NoteSummary => ({
  id,
  revision: "r",
  title,
  preview: "",
  pinned: false,
  trashed: false,
  editable: true,
  created_at: "0",
  modified_at: "0",
  path: `${title}.md`,
});

const press = (element: Element, init: KeyboardEventInit) => {
  const event = new KeyboardEvent("keydown", {
    key: "Escape",
    bubbles: true,
    cancelable: true,
    ...init,
  });
  element.dispatchEvent(event);
  return event;
};

async function editor() {
  const screen = await render(NoteEditor, {
    source: "# Draft\n\n",
    editable: true,
    onchange: vi.fn(),
    onopenlink: vi.fn(),
    onopennote: vi.fn(),
    resolve: async () => ({}),
    find: async (query: string) =>
      "Trip".startsWith(query) ? [summary("1", "Trip to Lisbon")] : [],
  });
  const text = screen.getByRole("textbox", { name: "Note" });
  await text.click();
  await userEvent.keyboard("{Control>}{End}{/Control}{Enter}{Enter}");
  return text;
}

test("a composing Escape leaves the link suggestion open", async () => {
  const text = await editor();
  await userEvent.keyboard("[[[[Trip");
  const list = page.getByRole("listbox", { name: "Link to a note" });
  await expect.element(list.getByRole("option", { name: /Trip to Lisbon/u })).toBeVisible();

  // The input method owns Escape until it cancels the composition: WebKit
  // flags it with isComposing, and every engine reports the legacy keyCode 229.
  for (const composition of [{ isComposing: true }, { keyCode: 229 }]) {
    press(text.element(), composition);
    await expect.element(list).toBeVisible();
  }

  press(text.element(), {});
  await expect.element(list).not.toBeInTheDocument();
});

test("a composing Escape leaves the slash menu open", async () => {
  const text = await editor();
  await userEvent.keyboard("/text");
  const menu = page.getByRole("listbox", { name: "Formatting" });
  await expect.element(menu).toBeVisible();

  for (const composition of [{ isComposing: true }, { keyCode: 229 }]) {
    press(text.element(), composition);
    await expect.element(menu).toBeVisible();
  }

  press(text.element(), {});
  await expect.element(menu).not.toBeInTheDocument();
});
