import { expect, test } from "vitest";
import { render } from "vitest-browser-svelte";
import "$styles/global.css";
import TaskCheck from "../components/TaskCheck.svelte";

test("the in-app reduce-motion switch stills the completion mark", async () => {
  const screen = await render(TaskCheck, {
    status: "done",
    label: "Done",
    ontoggle: () => {},
  });
  const mark = screen.container.querySelector(".mark");
  if (!(mark instanceof HTMLElement)) throw new Error("the done box draws a mark");
  expect(getComputedStyle(mark).animationName).not.toBe("none");
  document.documentElement.dataset.reduceMotion = "true";
  try {
    expect(getComputedStyle(mark).animationName).toBe("none");
  } finally {
    delete document.documentElement.dataset.reduceMotion;
  }
});
