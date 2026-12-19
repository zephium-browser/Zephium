import "$styles/global.css";
import { createRawSnippet } from "svelte";
import { expect, test, vi } from "vitest";
import { render } from "vitest-browser-svelte";
import { userEvent } from "vitest/browser";
import Lift from "../components/Lift.svelte";

vi.mock("$shared/platform", () => ({ IS_WINDOWS: true, IS_MAC: false }));

test("the Windows lift carries painted thumbnails out of the card and back", async ({
  onTestFinished,
}) => {
  const card = document.createElement("article");
  card.dataset.cardId = "pages";
  for (const color of ["red", "blue"]) {
    const canvas = document.createElement("canvas");
    canvas.width = canvas.height = 1;
    const context = canvas.getContext("2d")!;
    context.fillStyle = color;
    context.fillRect(0, 0, 1, 1);
    card.append(canvas);
  }
  document.body.append(card);

  // Capture both short-lived copies at insertion, independent of animation timing.
  const frames: number[][] = [];
  const observer = new MutationObserver((changes) => {
    for (const change of changes) {
      for (const node of change.addedNodes) {
        if (!(node instanceof HTMLElement) || !node.matches("article[inert]")) continue;
        frames.push(
          [...node.querySelectorAll("canvas")].flatMap((canvas) => [
            ...canvas.getContext("2d")!.getImageData(0, 0, 1, 1).data,
          ]),
        );
      }
    }
  });
  observer.observe(document.body, { childList: true });
  onTestFinished(() => {
    observer.disconnect();
    card.remove();
  });

  const onclose = vi.fn();
  const screen = await render(Lift, {
    origin: card.getBoundingClientRect(),
    source: "pages",
    bounds: new DOMRect(0, 0, 1000, 760),
    title: "Pages",
    onclose,
    children: createRawSnippet(() => ({ render: () => "<p>Sources</p>" })),
  });
  await expect.element(screen.getByRole("dialog")).toHaveFocus();
  await userEvent.keyboard("{Escape}");
  await expect.poll(() => onclose.mock.calls.length).toBe(1);
  const pixels = [255, 0, 0, 255, 0, 0, 255, 255];
  expect(frames).toEqual([pixels, pixels]);
  expect(document.querySelector("article[inert]")).toBeNull();
  await screen.unmount();
});
