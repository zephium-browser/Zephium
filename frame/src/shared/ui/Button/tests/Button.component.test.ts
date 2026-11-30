import { expect, test, vi } from "vitest";
import { createRawSnippet } from "svelte";
import { render } from "vitest-browser-svelte";
import "$styles/global.css";
import Button from "../Button.svelte";

const words = (text: string) => createRawSnippet(() => ({ render: () => `<span>${text}</span>` }));

test("quiet is the flat fill a card or a canvas uses, at the one control size", async () => {
  const screen = await render(Button, { children: words("Retry"), variant: "quiet" });
  const button = screen.getByRole("button", { name: "Retry" }).element() as HTMLButtonElement;
  expect(button.classList.contains("ui-control")).toBe(true);
  const style = getComputedStyle(button);
  expect(style.minHeight).toBe(
    getComputedStyle(document.documentElement).getPropertyValue("--control-height").trim(),
  );
  expect(style.backgroundColor).not.toBe("rgba(0, 0, 0, 0)");
});

test("a link is text in its sentence: no control box, the sentence's own type", async () => {
  const onclick = vi.fn();
  const host = document.body.appendChild(document.createElement("p"));
  host.style.font = "17px serif";
  const screen = await render(Button, {
    target: host,
    props: { children: words("the page"), variant: "link", onclick },
  });
  const button = screen.getByRole("button", { name: "the page" }).element() as HTMLButtonElement;
  expect(button.classList.contains("ui-control")).toBe(false);
  const style = getComputedStyle(button);
  expect(style.display).toMatch(/^inline(-block)?$/);
  expect(style.fontSize).toBe("17px");
  expect(style.paddingInlineStart).toBe("0px");
  expect(style.textDecorationLine).toBe("underline");
  button.click();
  expect(onclick).toHaveBeenCalledTimes(1);
  host.remove();
});

test("a shortcut is drawn after the label in the button's own colour and kept out of its name", async () => {
  const screen = await render(Button, {
    children: words("Open"),
    variant: "primary",
    shortcut: ["↩"],
    "aria-keyshortcuts": "Enter",
  });
  const button = screen.getByRole("button", { name: "Open" }).element() as HTMLButtonElement;
  expect(button.getAttribute("aria-keyshortcuts")).toBe("Enter");
  const keys = button.querySelector<HTMLElement>(".ui-keys")!;
  expect(keys.dataset.tone).toBe("inherit");
  expect(keys.closest("[aria-hidden='true']")).not.toBeNull();
  expect(button.lastElementChild!.contains(keys)).toBe(true);
  expect(getComputedStyle(keys.querySelector("kbd")!).color).toBe(getComputedStyle(button).color);
});

test("attributes pass through: a pointer surface can keep a button out of the tab order", async () => {
  const screen = await render(Button, { children: words("Look"), variant: "ghost", tabindex: -1 });
  expect((screen.getByRole("button", { name: "Look" }).element() as HTMLElement).tabIndex).toBe(-1);
});
