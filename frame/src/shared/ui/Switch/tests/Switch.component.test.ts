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
