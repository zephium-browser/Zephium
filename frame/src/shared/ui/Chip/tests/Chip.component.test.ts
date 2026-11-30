import { expect, test, vi } from "vitest";
import { render } from "vitest-browser-svelte";
import "$styles/global.css";
import Chip from "../Chip.svelte";

test("a compact chip is a small tag that truncates rather than overflows", async () => {
  const onclick = vi.fn();
  const host = document.body.appendChild(document.createElement("div"));
  host.style.inlineSize = "80px";
  const screen = await render(Chip, {
    target: host,
    props: { label: "A long project name that will not fit", size: "compact", onclick },
  });
  const chip = screen.getByRole("button").element() as HTMLButtonElement;
  expect(chip.getBoundingClientRect().height).toBe(22);
  expect(chip.getBoundingClientRect().width).toBeLessThanOrEqual(80);
  expect(getComputedStyle(chip).textOverflow).toBe("ellipsis");
  chip.click();
  expect(onclick).toHaveBeenCalledTimes(1);
  host.remove();
});
