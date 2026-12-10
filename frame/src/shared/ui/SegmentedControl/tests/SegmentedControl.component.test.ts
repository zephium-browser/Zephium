import { afterEach, expect, test } from "vitest";
import { render } from "vitest-browser-svelte";
import "$styles/global.css";
import SegmentedControl from "../SegmentedControl.svelte";

afterEach(() => {
  delete document.documentElement.dataset.reduceMotion;
});

test("the in-app reduce-motion switch stills the travelling thumb", async () => {
  const screen = await render(SegmentedControl, {
    label: "Theme",
    options: [
      { value: "light", label: "Light" },
      { value: "dark", label: "Dark" },
    ],
    value: "light",
  });
  const thumb = screen.container.querySelector(".thumb");
  if (!(thumb instanceof HTMLElement)) throw new Error("the control draws its thumb");
  expect(getComputedStyle(thumb).transitionProperty).not.toBe("none");
  document.documentElement.dataset.reduceMotion = "true";
  expect(getComputedStyle(thumb).transitionProperty).toBe("none");
});
