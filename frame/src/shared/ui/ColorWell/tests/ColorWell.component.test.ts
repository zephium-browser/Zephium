import { expect, test, vi } from "vitest";
import { render } from "vitest-browser-svelte";
import { userEvent } from "vitest/browser";
import ColorWell from "../ColorWell.svelte";

async function setup() {
  const onchange = vi.fn();
  const screen = await render(ColorWell, {
    label: "Color",
    hexLabel: "Hex color",
    value: "#112233",
    invalidLabel: "Not a color",
    onchange,
  });
  const input = screen.getByRole("textbox", { name: "Hex color" });
  await userEvent.fill(input, "aabbcc");
  return { input, onchange };
}

test.each([
  { key: "Enter", isComposing: true },
  { key: "Escape", isComposing: true },
  { key: "Enter", isComposing: false, keyCode: 229 },
])("an input method's $key leaves the hex draft alone", async (event) => {
  const { input, onchange } = await setup();
  input
    .element()
    .dispatchEvent(new KeyboardEvent("keydown", { ...event, bubbles: true, cancelable: true }));
  await expect.element(input).toHaveValue("aabbcc");
  expect(onchange).not.toHaveBeenCalled();
});

test("a plain Escape puts the saved color back", async () => {
  const { input, onchange } = await setup();
  await userEvent.keyboard("{Escape}");
  await expect.element(input).toHaveValue("112233");
  expect(onchange).not.toHaveBeenCalled();
});

test("a plain Enter commits a complete color", async () => {
  const { onchange } = await setup();
  await userEvent.keyboard("{Enter}");
  expect(onchange).toHaveBeenCalledWith("#aabbcc");
});
