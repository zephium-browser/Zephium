import { expect, test, vi } from "vitest";
import { userEvent } from "vitest/browser";
import { render } from "vitest-browser-svelte";
import NoteEditor from "../components/editor/NoteEditor.svelte";

async function editor(source: string, edge: "start" | "end") {
  const screen = await render(NoteEditor, {
    source,
    editable: true,
    onchange: vi.fn(),
    onopenlink: vi.fn(),
    onopennote: vi.fn(),
    resolve: async () => ({}),
    find: async () => [],
  });
  const text = screen.getByRole("textbox", { name: "Note" });
  await text.click();
  // Home and End may scroll the document without moving the caret.
  const line = text.getByText(source.trim()).element();
  const selection = document.getSelection()!;
  selection.selectAllChildren(line);
  if (edge === "start") selection.collapseToStart();
  else selection.collapseToEnd();
  return text;
}

test("a typed address is linked whole, without the space that ends it", async () => {
  const text = await editor("See \n", "end");
  await userEvent.keyboard("https://example.com ");
  const link = text.element().querySelector("a[href]");
  expect(link?.getAttribute("href")).toBe("https://example.com");
  expect(link?.textContent).toBe("https://example.com");
});

test("an address at the start of a line is linked whole too", async () => {
  const text = await editor("Body\n", "start");
  await userEvent.keyboard("www.example.com ");
  expect(text.element().textContent).toBe("www.example.com Body");
  const link = text.element().querySelector("a[href]");
  expect(link?.getAttribute("href")).toBe("http://www.example.com");
  expect(link?.textContent).toBe("www.example.com");
});
