import "$styles/global.css";
import { createRawSnippet } from "svelte";
import { afterEach, expect, test, vi } from "vitest";
import { render } from "vitest-browser-svelte";
import { page, userEvent } from "vitest/browser";
import FocusView from "../FocusView.svelte";
import Host from "./Host.svelte";

const bounds = () => new DOMRect(0, 0, 1000, 760);
const body = (html: string) => createRawSnippet(() => ({ render: () => html }));
const mod = navigator.userAgent.includes("Mac") ? "Meta" : "Control";
const box = (element: Element) => {
  const rect = element.getBoundingClientRect();
  return [rect.left, rect.top, rect.right, rect.bottom];
};

function card(id: string, focusable = false) {
  const element = document.createElement("article");
  element.dataset.cardId = id;
  if (focusable) element.tabIndex = 0;
  Object.assign(element.style, {
    position: "fixed",
    left: "80px",
    top: "90px",
    width: "240px",
    height: "140px",
    background: "var(--color-surface)",
  });
  document.body.append(element);
  return element;
}

afterEach(() => {
  delete document.documentElement.dataset.reduceMotion;
});

test("grows out of the card it names, hides it while open and folds back into it on Escape", async () => {
  await page.viewport(1000, 760);
  const source = card("result:1");
  const onclose = vi.fn();
  const screen = await render(FocusView, {
    origin: source.getBoundingClientRect(),
    source: "result:1",
    bounds: bounds(),
    title: "Weekend in Lisbon",
    onclose,
    children: body("<p>The whole document.</p>"),
  });
  await expect.element(screen.getByRole("dialog", { name: "Weekend in Lisbon" })).toBeVisible();
  await expect.element(screen.getByText("The whole document.")).toBeVisible();
  await expect.poll(() => source.style.visibility).toBe("hidden");
  await userEvent.keyboard("{Escape}");
  await expect.poll(() => onclose.mock.calls.length, { timeout: 2000 }).toBe(1);
  expect(source.style.visibility).toBe("");
  expect(source.style.viewTransitionName).toBe("");
  expect(document.documentElement.className).not.toMatch(/focus-(morph|return|resize)/u);
  await screen.unmount();
  expect(document.documentElement.classList.contains("focus-open")).toBe(false);
  source.remove();
});

test("with its source gone it grows from the centre and closes from the button", async () => {
  await page.viewport(1000, 760);
  const transition = vi.spyOn(document, "startViewTransition");
  const onclose = vi.fn();
  const screen = await render(FocusView, {
    origin: new DOMRect(10, 10, 200, 100),
    source: "gone",
    bounds: bounds(),
    title: "Sources",
    onclose,
    children: body("<p>Rows.</p>"),
  });
  await expect.element(screen.getByRole("dialog", { name: "Sources" })).toBeVisible();
  expect(transition).not.toHaveBeenCalled();
  await screen.getByRole("button", { name: "Close", exact: true }).click();
  await expect.poll(() => onclose.mock.calls.length, { timeout: 2000 }).toBe(1);
  transition.mockRestore();
  await screen.unmount();
});

test("one click on the scrim closes; a click inside does not", async () => {
  await page.viewport(1000, 760);
  const onclose = vi.fn();
  const screen = await render(Host, { bounds: bounds(), onclose });
  const dialog = screen.getByRole("dialog", { name: "Stripe" });
  await expect.element(dialog).toBeVisible();
  dialog.element().dispatchEvent(new PointerEvent("pointerdown", { bubbles: true, button: 0 }));
  const scrim = document.querySelector<HTMLElement>(".scrim")!;
  expect(getComputedStyle(scrim).backgroundColor).not.toBe("rgba(0, 0, 0, 0)");
  scrim.dispatchEvent(new PointerEvent("pointerdown", { bubbles: true, button: 0 }));
  await expect.poll(() => onclose.mock.calls.length, { timeout: 2000 }).toBe(1);
  await screen.unmount();
});

test("regular keeps 48 px from the edges, its header sticks over the scrolling well", async () => {
  await page.viewport(1000, 760);
  const screen = await render(Host, { bounds: bounds(), onclose: vi.fn() });
  const dialog = screen.getByRole("dialog", { name: "Stripe" });
  await expect.element(dialog).toBeVisible();
  await expect.poll(() => box(dialog.element())).toEqual([48, 48, 952, 712]);
  const well = dialog.element().querySelector<HTMLElement>(".well")!;
  const header = () => dialog.element().querySelector<HTMLElement>(".focus-header")!;
  expect(header().getBoundingClientRect().top).toBe(48);
  well.scrollTop = 600;
  await expect.poll(() => well.hasAttribute("data-focus-scrolled")).toBe(true);
  expect(header().getBoundingClientRect().top).toBe(48);
  // The title stays clear of the view's own controls.
  const controls = dialog.element().querySelector<HTMLElement>(".controls")!;
  const title = screen.getByRole("heading", { name: "Stripe" }).element();
  expect(title.getBoundingClientRect().right).toBeLessThanOrEqual(
    controls.getBoundingClientRect().left,
  );
  await screen.unmount();
});

test("Bigger takes the same view to 24 px from the edges, and the kind remembers it", async () => {
  await page.viewport(1000, 760);
  const onsize = vi.fn();
  const first = await render(FocusView, {
    bounds: bounds(),
    kind: "probe:remember",
    preferred: { width: 600, height: 400 },
    hug: false,
    title: "Table",
    onclose: vi.fn(),
    onsize,
    children: body("<p>Rows.</p>"),
  });
  const dialog = first.getByRole("dialog", { name: "Table" });
  await expect.element(dialog).toBeVisible();
  await expect.poll(() => box(dialog.element())).toEqual([200, 180, 800, 580]);
  await first.getByRole("button", { name: "Bigger", exact: true }).click();
  await expect.poll(() => box(dialog.element())).toEqual([24, 24, 976, 736]);
  expect(onsize).toHaveBeenLastCalledWith("large");
  await expect.element(first.getByRole("button", { name: "Smaller", exact: true })).toBeVisible();
  await userEvent.keyboard(`{${mod}>}-{/${mod}}`);
  await expect.poll(() => box(dialog.element())).toEqual([200, 180, 800, 580]);
  await userEvent.keyboard(`{${mod}>}={/${mod}}`);
  await expect.poll(() => box(dialog.element())).toEqual([24, 24, 976, 736]);
  await first.unmount();

  const second = await render(FocusView, {
    bounds: bounds(),
    kind: "probe:remember",
    preferred: { width: 600, height: 400 },
    hug: false,
    title: "Another table",
    onclose: vi.fn(),
    children: body("<p>Rows.</p>"),
  });
  const again = second.getByRole("dialog", { name: "Another table" });
  await expect.element(again).toBeVisible();
  await expect.poll(() => box(again.element())).toEqual([24, 24, 976, 736]);
  await second.unmount();
});

test("focus moves to the first control, Tab stays inside, and returns to the source card", async () => {
  await page.viewport(1000, 760);
  const source = card("note", true);
  const opener = document.createElement("button");
  opener.textContent = "Opener";
  document.body.append(opener);
  opener.focus();
  const screen = await render(FocusView, {
    source: "note",
    bounds: bounds(),
    title: "Plan",
    onclose: vi.fn(),
    children: body("<p><button>Make tasks</button></p>"),
  });
  const action = screen.getByRole("button", { name: "Make tasks" });
  await expect.element(action).toHaveFocus();
  await userEvent.keyboard("{Tab}");
  await expect.element(screen.getByRole("button", { name: "Bigger", exact: true })).toHaveFocus();
  await userEvent.keyboard("{Tab}");
  await expect.element(screen.getByRole("button", { name: "Close", exact: true })).toHaveFocus();
  await userEvent.keyboard("{Tab}");
  await expect.element(action).toHaveFocus();
  await userEvent.keyboard("{Shift>}{Tab}{/Shift}");
  await expect.element(screen.getByRole("button", { name: "Close", exact: true })).toHaveFocus();
  (document.activeElement as HTMLElement).blur();
  await screen.unmount();
  expect(document.activeElement).toBe(source);
  source.remove();
  opener.remove();
});

test("without a source focus goes back to what held it before", async () => {
  await page.viewport(1000, 760);
  const opener = document.createElement("button");
  opener.textContent = "Opener";
  document.body.append(opener);
  opener.focus();
  const screen = await render(FocusView, {
    bounds: bounds(),
    title: "Reading",
    onclose: vi.fn(),
    children: body("<p>Only words.</p>"),
  });
  const dialog = screen.getByRole("dialog", { name: "Reading" });
  await expect.element(dialog).toBeVisible();
  // Nothing to press in the content: the well holds focus, so the keys scroll it.
  await expect.poll(() => document.activeElement?.classList.contains("well")).toBe(true);
  (document.activeElement as HTMLElement).blur();
  await screen.unmount();
  expect(document.activeElement).toBe(opener);
  opener.remove();
});

test("finishing the morph keeps keyboard focus in an editor the content focused", async () => {
  await page.viewport(1000, 760);
  const source = card("message");
  let finish!: () => void;
  const finished = new Promise<void>((resolve) => (finish = resolve));
  const transition = vi.spyOn(document, "startViewTransition").mockImplementation((update) => {
    const updateCallbackDone = Promise.resolve(typeof update === "function" ? update() : undefined);
    return { finished, updateCallbackDone } as ViewTransition;
  });
  const screen = await render(FocusView, {
    source: "message",
    bounds: bounds(),
    hug: false,
    title: "Session",
    onclose: vi.fn(),
    children: body('<textarea aria-label="Message"></textarea>'),
  });
  try {
    const message = screen.getByRole("textbox", { name: "Message" });
    await message.click();
    await userEvent.keyboard("Review these");
    expect(transition).toHaveBeenCalledOnce();
    finish();
    await finished;
    await userEvent.keyboard(" parser changes");
    await expect.element(message).toHaveValue("Review these parser changes");
    expect(document.activeElement).toBe(message.element());
  } finally {
    finish();
    await screen.unmount();
    transition.mockRestore();
    source.remove();
  }
});

test("reduced motion fades in place: no morph, the card stays drawn", async () => {
  await page.viewport(1000, 760);
  document.documentElement.dataset.reduceMotion = "true";
  const source = card("quiet");
  const transition = vi.spyOn(document, "startViewTransition");
  const onclose = vi.fn();
  const screen = await render(FocusView, {
    source: "quiet",
    bounds: bounds(),
    title: "Quiet",
    onclose,
    children: body("<p>Still.</p>"),
  });
  await expect.element(screen.getByRole("dialog", { name: "Quiet" })).toBeVisible();
  const animations = screen
    .getByRole("dialog", { name: "Quiet" })
    .element()
    .getAnimations()
    .map((animation) => (animation.effect as KeyframeEffect).getKeyframes());
  expect(animations.flat().some((frame) => frame.transform !== undefined)).toBe(false);
  expect(source.style.visibility).toBe("");
  await screen.getByRole("button", { name: "Bigger", exact: true }).click();
  await userEvent.keyboard("{Escape}");
  await expect.poll(() => onclose.mock.calls.length, { timeout: 1000 }).toBe(1);
  expect(transition).not.toHaveBeenCalled();
  transition.mockRestore();
  await screen.unmount();
  source.remove();
});

test("only one is open: a second view dismisses the first", async () => {
  await page.viewport(1000, 760);
  const first = vi.fn();
  const one = await render(FocusView, {
    bounds: bounds(),
    title: "First",
    onclose: first,
    children: body("<p>One.</p>"),
  });
  await expect.element(one.getByRole("dialog", { name: "First" })).toBeVisible();
  const two = await render(FocusView, {
    bounds: bounds(),
    title: "Second",
    onclose: vi.fn(),
    children: body("<p>Two.</p>"),
  });
  expect(first).toHaveBeenCalledOnce();
  await expect.element(two.getByRole("dialog", { name: "Second" })).toBeVisible();
  await one.unmount();
  await two.unmount();
});

test("the desk behind is inert while open and given back after", async () => {
  await page.viewport(1000, 760);
  const desk = document.createElement("div");
  desk.innerHTML = "<button>On the desk</button>";
  document.body.append(desk);
  const screen = await render(Host, { bounds: bounds(), onclose: vi.fn(), behind: desk });
  await expect.element(screen.getByRole("dialog", { name: "Stripe" })).toBeVisible();
  expect(desk.inert).toBe(true);
  await expect.element(screen.getByRole("button", { name: "stripe.com" })).toHaveFocus();
  await screen.unmount();
  expect(desk.inert).toBe(false);
  desk.remove();
});
