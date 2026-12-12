import { expect, test, vi } from "vitest";
import { userEvent } from "vitest/browser";
import { render } from "vitest-browser-svelte";
import NoteEditor from "../components/editor/NoteEditor.svelte";

async function editor(source: string) {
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
  return text;
}

test("a typed address is linked whole, without the space that ends it", async () => {
  const text = await editor("See \n");
  await text.getByText("See").click();
  await userEvent.keyboard("{End}https://example.com ");
  const link = text.element().querySelector("a[href]");
  expect(link?.getAttribute("href")).toBe("https://example.com");
  expect(link?.textContent).toBe("https://example.com");
});

test("an address at the start of a line is linked whole too", async () => {
  const text = await editor("Body\n");
  await text.getByText("Body").click();
  await userEvent.keyboard("{Home}www.example.com ");
  const link = text.element().querySelector("a[href]");
  expect(link?.getAttribute("href")).toBe("http://www.example.com");
  expect(link?.textContent).toBe("www.example.com");
});
