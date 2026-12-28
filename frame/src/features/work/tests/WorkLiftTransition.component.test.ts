import "$styles/global.css";
import { createRawSnippet } from "svelte";
import { expect, test, vi } from "vitest";
import { render } from "vitest-browser-svelte";
import { userEvent } from "vitest/browser";
import Lift from "../components/Lift.svelte";

vi.mock("$shared/platform", () => ({ IS_WINDOWS: false, IS_MAC: true, IS_CHROMIUM: false }));

function openCard() {
  const card = document.createElement("article");
  card.dataset.cardId = "report";
  card.textContent = "Report";
  document.body.append(card);
  const onclose = vi.fn();
  const open = () =>
    render(Lift, {
      origin: card.getBoundingClientRect(),
      source: "report",
      bounds: new DOMRect(0, 0, 900, 700),
      title: "Report",
      hug: false,
      onclose,
      children: createRawSnippet(() => ({ render: () => "<p>Results</p>" })),
    });
  return { card, onclose, open };
}

test("skipping a transition still opens the dialog and restores its card", async ({
  onTestFinished,
}) => {
  const { card, onclose, open } = openCard();
  const start = document.startViewTransition.bind(document);
  const transitions = vi.spyOn(document, "startViewTransition").mockImplementation((update) => {
    const change = start(update);
    change.skipTransition();
    return change;
  });
  onTestFinished(() => {
    transitions.mockRestore();
    card.remove();
  });
  const screen = await open();
  await expect.element(screen.getByRole("dialog")).toHaveFocus();
  expect(card.style.visibility).toBe("hidden");
  await userEvent.keyboard("{Escape}");
  await expect.poll(() => onclose.mock.calls.length).toBe(1);
  expect(transitions).toHaveBeenCalledTimes(2);
  expect(card.style.visibility).toBe("");
  expect(card.style.viewTransitionName).toBe("");
  expect(document.documentElement.classList.contains("work-lift-open")).toBe(false);
  await screen.unmount();
});

test("a failed transition starts the local animation and cleans up a cancelled copy", async ({
  onTestFinished,
}) => {
  const { card, onclose, open } = openCard();
  const transitions = vi.spyOn(document, "startViewTransition").mockImplementation(() => {
    throw new DOMException("Transition unavailable", "InvalidStateError");
  });
  const copies: HTMLElement[] = [];
  const observer = new MutationObserver((changes) => {
    for (const change of changes) {
      for (const node of change.addedNodes) {
        if (!(node instanceof HTMLElement) || !node.matches("article[inert]")) continue;
        copies.push(node);
        for (const animation of node.getAnimations()) animation.cancel();
      }
    }
  });
  observer.observe(document.body, { childList: true });
  onTestFinished(() => {
    observer.disconnect();
    transitions.mockRestore();
    card.remove();
  });
  const screen = await open();
  await expect.element(screen.getByRole("dialog")).toHaveFocus();
  expect(copies).toHaveLength(1);
  await expect.poll(() => copies[0]?.isConnected).toBe(false);
  expect(card.style.viewTransitionName).toBe("");
  expect(document.documentElement.classList.contains("work-lift-morph")).toBe(false);
  await userEvent.keyboard("{Escape}");
  await expect.poll(() => onclose.mock.calls.length).toBe(1);
  expect(card.style.visibility).toBe("");
  expect(document.documentElement.classList.contains("work-lift-return")).toBe(false);
  await screen.unmount();
});

for (const phase of ["open", "close"]) {
  test(`a late ${phase} callback leaves a reused card alone`, async ({ onTestFinished }) => {
    const { card, onclose, open } = openCard();
    const start = document.startViewTransition.bind(document);
    let release!: () => void;
    const wait = new Promise<void>((done) => (release = done));
    let held: ViewTransition | undefined;
    const transitions = vi.spyOn(document, "startViewTransition").mockImplementation((update) => {
      if (typeof update !== "function") throw new Error("expected a view update");
      if (phase === "close" && !card.style.visibility) return start(update);
      held = start(async () => {
        await wait;
        await update();
      });
      return held;
    });
    onTestFinished(() => {
      release();
      transitions.mockRestore();
      card.remove();
    });
    const screen = await open();
    if (phase === "close") {
      await expect.element(screen.getByRole("dialog")).toHaveFocus();
      await userEvent.keyboard("{Escape}");
    }
    await expect.poll(() => !!held).toBe(true);
    await screen.unmount();
    release();
    await held!.finished;
    expect(card.style.visibility).toBe("");
    expect(card.style.viewTransitionName).toBe("");
    expect(onclose).not.toHaveBeenCalled();
  });
}
