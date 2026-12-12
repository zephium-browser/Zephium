import { afterEach, expect, test } from "vitest";
import { render } from "vitest-browser-svelte";
import "$styles/global.css";
import DragMark from "../DragMark.svelte";

afterEach(() => {
  delete document.documentElement.dataset.reduceMotion;
});

test("the in-app reduce-motion switch stills the carried tab", async () => {
  await render(DragMark, { x: 40, y: 40, image: null, title: "Example" });
  const card = document.querySelector<HTMLElement>(".drag-card");
  if (!(card instanceof HTMLElement)) throw new Error("the mark draws its card");
  expect(getComputedStyle(card).animationName).not.toBe("none");
  document.documentElement.dataset.reduceMotion = "true";
  expect(getComputedStyle(card).animationName).toBe("none");
});
