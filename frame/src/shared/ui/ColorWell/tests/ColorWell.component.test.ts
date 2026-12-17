import { expect, test, vi } from "vitest";
import { render } from "vitest-browser-svelte";
import { userEvent } from "vitest/browser";
import ColorWell from "../ColorWell.svelte";

const setup = async () => {
  const onchange = vi.fn();
  const screen = await render(ColorWell, {
    label: "Accent",
    hexLabel: "Accent hex",
    value: "#112233",
    invalidLabel: "Not a colour",
    onchange,
  });
  const hex = screen.getByRole("textbox", { name: "Accent hex" });
  return { onchange, hex };
};

test("a composing Escape stays with the input method", async () => {
  const { onchange, hex } = await setup();
  await hex.fill("#AABBCC");
  hex
    .element()
    .dispatchEvent(
      new KeyboardEvent("keydown", { key: "Escape", bubbles: true, isComposing: true }),
    );
  await expect.element(hex).toHaveValue("#AABBCC");
  expect(onchange).not.toHaveBeenCalled();
});

test("a composing Enter does not commit the typed colour", async () => {
  const { onchange, hex } = await setup();
  await hex.fill("#AABBCC");
  hex
    .element()
    .dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", bubbles: true, keyCode: 229 }));
  expect(onchange).not.toHaveBeenCalled();
  await expect.element(hex).toHaveValue("#AABBCC");
  await userEvent.keyboard("{Enter}");
  expect(onchange).toHaveBeenCalledWith("#aabbcc");
});
