import "$styles/global.css";
import { expect, test } from "vitest";
import { render } from "vitest-browser-svelte";
import TaskState from "../index";

const states = [
  ["todo", "To do", "todo"],
  ["running", "Running", "running"],
  ["needs_you", "Needs you", "needs"],
  ["waiting", "Waiting", "waiting"],
  ["done", "Done", "done"],
] as const;

test.each(["light", "dark"])(
  "names every glyph and uses the state colour and requested size in %s",
  async (theme) => {
    const screen = await render(TaskState, { state: "todo" });
    screen.container.dataset.theme = theme;
    screen.container.dir = "rtl";
    const probe = document.createElement("span");
    screen.container.append(probe);
    for (const [state, name, token] of states) {
      for (const size of [12, 16] as const) {
        await screen.rerender({ state, size });
        const glyph = screen.getByRole("img", { name }).element();
        expect(glyph.getBoundingClientRect().width).toBe(size);
        probe.style.color = `var(--color-state-${token})`;
        expect(getComputedStyle(glyph).color).toBe(getComputedStyle(probe).color);
      }
    }
  },
);

test("only the visible running glyph rotates and reduced motion holds it still", async () => {
  const screen = await render(TaskState, { state: "running" });
  const root = document.documentElement;
  const previous = root.dataset.reduceMotion;
  const running = () =>
    screen.container.getAnimations({ subtree: true }).filter((a) => a.playState === "running");
  try {
    await expect.poll(() => running().length).toBe(1);
    expect(running()[0]?.effect?.getTiming().duration).toBe(1200);
    root.dataset.reduceMotion = "true";
    await expect.poll(() => running().length).toBe(0);
    expect(screen.container.querySelector("svg path")).toBeTruthy();
    root.dataset.reduceMotion = "false";
    screen.container.style.position = "fixed";
    screen.container.style.insetBlockStart = "4000px";
    await expect.poll(() => running().length).toBe(0);
    screen.container.style.insetBlockStart = "0";
    await expect.poll(() => running().length).toBe(1);
    await screen.rerender({ state: "done" });
    expect(screen.container.getAnimations({ subtree: true })).toHaveLength(0);
  } finally {
    if (previous === undefined) delete root.dataset.reduceMotion;
    else root.dataset.reduceMotion = previous;
  }
});
