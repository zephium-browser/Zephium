import { expect, test, vi } from "vitest";
import { render } from "vitest-browser-svelte";
import { userEvent } from "vitest/browser";
import Switch from "../Switch.svelte";

test("switch has a stable label and keyboard behavior", async () => {
  const onchange = vi.fn();
  const screen = await render(Switch, {
    label: "Reduce motion",
    description: "Limit animation",
    onchange,
  });
  const control = screen.getByRole("switch", { name: "Reduce motion" });
  await expect.element(control).toHaveAttribute("aria-checked", "false");
  await expect.element(control).toHaveAccessibleDescription("Limit animation");
  await userEvent.keyboard(navigator.platform.includes("Mac") ? "{Alt>}{Tab}{/Alt}" : "{Tab}");
  await expect.element(control).toHaveFocus();
  await userEvent.keyboard(" ");
  expect(onchange).toHaveBeenCalledWith(true);
  await expect.element(control).toBeChecked();
  await userEvent.keyboard(" ");
  expect(onchange).toHaveBeenLastCalledWith(false);
  await expect.element(control).not.toBeChecked();
});

function dragRight(control: HTMLButtonElement) {
  vi.spyOn(control, "setPointerCapture").mockImplementation(() => {});
  const send = (type: string, clientX: number) =>
    control.dispatchEvent(new PointerEvent(type, { bubbles: true, pointerId: 3, clientX }));
  send("pointerdown", 10);
  send("pointermove", 32);
  return () => send("pointerup", 32);
}

test("dragging requests a value but the thumb follows the owner", async () => {
  const onchange = vi.fn();
  const screen = await render(Switch, { label: "Reduce motion", checked: false, onchange });
  const control = screen.getByRole("switch").element() as HTMLButtonElement;
  const release = dragRight(control);
  await expect.poll(() => control.style.getPropertyValue("--progress")).toBe("1");
  release();
  control.dispatchEvent(new MouseEvent("click", { bubbles: true, detail: 1 }));

  expect(onchange.mock.calls).toEqual([[true]]);
  await expect.poll(() => control.style.getPropertyValue("--progress")).toBe("0");
  expect(control).toHaveAttribute("aria-checked", "false");
  await screen.rerender({ checked: true });
  await expect.poll(() => control.style.getPropertyValue("--progress")).toBe("1");
  expect(control).toHaveAttribute("aria-checked", "true");
});

test("a pending drag without a follow-up click does not swallow a keyboard retry", async () => {
  const onchange = vi.fn();
  const screen = await render(Switch, { label: "Reduce motion", checked: false, onchange });
  const control = screen.getByRole("switch").element() as HTMLButtonElement;
  const release = dragRight(control);
  release();
  await screen.rerender({ disabled: true });
  await screen.rerender({ disabled: false });
  control.focus();
  await userEvent.keyboard(" ");
  expect(onchange.mock.calls).toEqual([[true], [true]]);
});

test("disabling a switch during a drag cancels the change", async () => {
  const onchange = vi.fn();
  const screen = await render(Switch, { label: "Reduce motion", checked: false, onchange });
  const control = screen.getByRole("switch").element() as HTMLButtonElement;
  const release = dragRight(control);
  await screen.rerender({ disabled: true });
  release();
  expect(onchange).not.toHaveBeenCalled();
  await expect.poll(() => control.style.getPropertyValue("--progress")).toBe("0");
});

test("in RTL the checked thumb rests at the inline end, the left edge", async () => {
  const previous = document.documentElement.getAttribute("dir");
  document.documentElement.dir = "rtl";
  try {
    const screen = await render(Switch, { label: "Reduce motion", checked: true });
    const control = screen.getByRole("switch", { name: "Reduce motion" }).element() as HTMLElement;
    const thumb = control.querySelector<HTMLElement>(".thumb")!;
    const track = control.getBoundingClientRect();
    // Checked is the end of the track: the left side in RTL, one 2px track
    // padding in. Measured physically, so a thumb still translated to the
    // right (the LTR direction) fails by the whole travel.
    await expect.poll(() => Math.round(thumb.getBoundingClientRect().left - track.left)).toBe(2);
  } finally {
    if (previous === null) document.documentElement.removeAttribute("dir");
    else document.documentElement.setAttribute("dir", previous);
  }
});
