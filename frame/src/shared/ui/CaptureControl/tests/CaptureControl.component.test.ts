import { expect, test, vi } from "vitest";
import { render } from "vitest-browser-svelte";
import { Camera01Icon, Mic01Icon } from "@hugeicons/core-free-icons";
import Icon from "../../Icon/Icon.svelte";
import CaptureControl from "../CaptureControl.svelte";

const drawn = (root: Element) => root.querySelector("svg")!.innerHTML;

test("a live camera reads as recording and opens its menu under itself", async () => {
  const onOpen = vi.fn();
  const screen = await render(CaptureControl, {
    onOpen,
    site: "https://call.example/",
    capture: { camera: "active", microphone: "active" },
  });
  const control = screen.getByRole("button", {
    name: "Camera and microphone for https://call.example/",
  });
  await expect.element(control).toHaveAttribute("title", "Camera in use, Microphone in use");
  await expect.element(control).toHaveAttribute("aria-haspopup", "menu");
  await expect.element(control).toHaveAttribute("data-live");
  await control.click();
  expect(onOpen).toHaveBeenCalledOnce();
  const [x, y] = onOpen.mock.calls[0] as [number, number];
  const rect = control.element().getBoundingClientRect();
  expect(x).toBe(rect.left);
  expect(y).toBe(rect.bottom);
});

test("the mark follows the live device as capture changes", async () => {
  const screen = await render(CaptureControl, {
    onOpen: vi.fn(),
    site: "https://call.example/",
    capture: { camera: "muted", microphone: "active" },
  });
  const control = screen.getByRole("button", {
    name: "Camera and microphone for https://call.example/",
  });
  await expect.element(control).toHaveAttribute("data-live");
  const reference = await render(Icon, { icon: Mic01Icon, size: 13 });
  expect(drawn(control.element())).toBe(drawn(reference.container));

  await screen.rerender({ capture: { camera: "active", microphone: "muted" } });
  await reference.rerender({ icon: Camera01Icon });
  await expect.element(control).toHaveAttribute("data-live");
  expect(drawn(control.element())).toBe(drawn(reference.container));

  await screen.rerender({ capture: { camera: "muted", microphone: "muted" } });
  await expect.element(control).not.toHaveAttribute("data-live");
  expect(drawn(control.element())).toBe(drawn(reference.container));
});

test("muted capture is labelled truthfully and is not drawn as recording", async () => {
  const screen = await render(CaptureControl, {
    onOpen: vi.fn(),
    site: "https://call.example/",
    capture: { camera: "none", microphone: "muted" },
  });
  const control = screen.getByRole("button", {
    name: "Camera and microphone for https://call.example/",
  });
  await expect.element(control).toHaveAttribute("title", "Microphone muted");
  await expect.element(control).not.toHaveAttribute("data-live");
});
