import { expect, test, vi } from "vitest";
import { page, userEvent } from "vitest/browser";
import { render } from "vitest-browser-svelte";
import type { NoteReader } from "$domain/notes";
import NoteEditor from "../components/editor/NoteEditor.svelte";

const press = (element: Element, init: KeyboardEventInit) =>
  element.dispatchEvent(
    new KeyboardEvent("keydown", { key: "Escape", bubbles: true, cancelable: true, ...init }),
  );

test("an engine without URL.parse can add a link", async () => {
  class WebViewURL extends URL {}
  Object.defineProperty(WebViewURL, "parse", { value: undefined });
  vi.stubGlobal("URL", WebViewURL);
  try {
    const { field, read } = await openLink();
    await field.fill("docs.example.test/hello");
    await userEvent.keyboard("{Enter}");
    expect(read()).toContain("[See the desk](https://docs.example.test/hello)");
  } finally {
    vi.unstubAllGlobals();
  }
});

async function openLink(source = "See the desk", select = true) {
  const change = vi.fn<(read: NoteReader) => void>();
  const screen = await render(NoteEditor, {
    source: "# Draft\n\n" + source,
    editable: true,
    onchange: change,
    onopenlink: vi.fn(),
    onopennote: vi.fn(),
    resolve: async () => ({}),
    find: async () => [],
  });
  const text = screen.getByRole("textbox", { name: "Note" });
  await text.click();
  const line = text.getByText("See the desk").element();
  const selection = document.getSelection()!;
  selection.selectAllChildren(line);
  if (select) await page.getByRole("button", { name: "Link", exact: true }).click();
  else {
    selection.collapseToEnd();
    await userEvent.keyboard(
      navigator.platform.includes("Mac") ? "{Meta>}k{/Meta}" : "{Control>}k{/Control}",
    );
  }
  const field = page.getByRole("textbox", { name: "Link" });
  await expect.element(field).toBeVisible();
  return { text, field, read: () => change.mock.calls.at(-1)?.[0]() };
}

test.each([
  ["example.com", "https://example.com"],
  ["example.com:8443/path", "https://example.com:8443/path"],
  ["http://localhost:3000", "http://localhost:3000"],
  ["mailto:reader@example.com", "mailto:reader@example.com"],
])(
  "linking a selection to %s keeps its label and writes the destination to Markdown",
  async (input, url) => {
    const { field, text, read } = await openLink();
    await field.fill(input);
    await userEvent.keyboard("{Enter}");
    await expect.element(field).not.toBeInTheDocument();
    expect(text.element().querySelector("a")?.getAttribute("href")).toBe(url);
    expect(read()).toContain(`[See the desk](${url})`);
  },
);

test("the address itself becomes the label at a caret", async () => {
  const { field, read } = await openLink("See the desk", false);
  await field.fill("localhost:8080/guide");
  await page.getByRole("button", { name: "Link", exact: true }).click();
  await expect.element(field).not.toBeInTheDocument();
  expect(read()).toContain("See the desk[localhost:8080/guide](https://localhost:8080/guide)");
});

test("an invalid link can be corrected without losing the selection", async () => {
  const { field, read } = await openLink();
  for (const invalid of ["not a url", "https://not%20a%20url", "example.com:90000"]) {
    await field.fill(invalid);
    await userEvent.keyboard("{Enter}");
    await expect.element(field).toHaveValue(invalid);
    expect((field.element() as HTMLInputElement).validationMessage).toBe(
      "Enter a valid website or URL.",
    );
    expect(read()).toBeUndefined();
  }
  await field.fill("docs.example.test/help");
  await page.getByRole("button", { name: "Link", exact: true }).click();
  await expect.element(field).not.toBeInTheDocument();
  expect(read()).toContain("[See the desk](https://docs.example.test/help)");
});

test("an empty address still removes a link", async () => {
  const { field, read } = await openLink("[See the desk](https://example.com)");
  await expect.element(field).toHaveValue("https://example.com");
  await field.fill("");
  await userEvent.keyboard("{Enter}");
  await expect.element(field).not.toBeInTheDocument();
  expect(read()?.trim()).toBe("# Draft\n\nSee the desk");
});

test("a composing Escape leaves the link field open", async () => {
  const { field } = await openLink();
  await userEvent.keyboard("example.com");

  for (const composition of [{ isComposing: true }, { keyCode: 229 }]) {
    press(field.element(), composition);
    await expect.element(field).toBeVisible();
    await expect.element(field).toHaveValue("example.com");
  }

  press(field.element(), {});
  await expect.element(field).not.toBeInTheDocument();
});
