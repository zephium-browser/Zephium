import "$styles/global.css";
import { createRawSnippet } from "svelte";
import { expect, test, vi } from "vitest";
import { render } from "vitest-browser-svelte";
import Lift from "../components/Lift.svelte";

vi.mock("$shared/platform", () => ({ IS_WINDOWS: false, IS_MAC: false, IS_CHROMIUM: true }));

test("a quick return on Chromium outside Windows leaves no card copy after unmount", async ({
  onTestFinished,
}) => {
  const card = document.createElement("article");
  card.dataset.cardId = "report";
  card.textContent = "Report";
  document.body.append(card);
  const transition = vi.spyOn(document, "startViewTransition").mockImplementation(() => {
    throw new Error("Unexpected document transition");
  });
  // Keep the opening fade and the return pending until the lift is gone.
  const animate = vi.spyOn(Element.prototype, "animate").mockImplementation(() => new Animation());
  onTestFinished(() => {
    animate.mockRestore();
    transition.mockRestore();
    card.remove();
  });

  const onclose = vi.fn();
  const screen = await render(Lift, {
    origin: card.getBoundingClientRect(),
    source: "report",
    bounds: new DOMRect(0, 0, 1000, 760),
    hug: false,
    title: "Report",
    onclose,
    children: createRawSnippet(() => ({ render: () => "<p>Results</p>" })),
  });
  await expect.element(screen.getByRole("dialog")).toHaveFocus();
  const copies = () => [...document.querySelectorAll("article[inert]")];
  expect(copies()).toHaveLength(1);
  const [opening] = copies();
  window.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape" }));
  expect(transition).not.toHaveBeenCalled();
  expect(copies()).toHaveLength(1);
  expect(copies()[0]).not.toBe(opening);
  await screen.unmount();
  expect(copies()).toHaveLength(0);
  expect(card.style.visibility).toBe("");
  expect(onclose).not.toHaveBeenCalled();
});
