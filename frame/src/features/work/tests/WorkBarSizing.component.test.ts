import "$styles/global.css";
import { afterEach, expect, test, vi } from "vitest";
import { page, userEvent } from "vitest/browser";
import { render } from "vitest-browser-svelte";
import { IS_MAC } from "$shared/platform";
import WorkBar from "../components/bar/WorkBar.svelte";

vi.mock("$shared/ipc/bindings", async () => {
  const { mockBindings } = await import("$shared/testing/bindings");
  return mockBindings({});
});

afterEach(() => vi.restoreAllMocks());

async function open(fallback = false) {
  if (fallback) {
    const supports = CSS.supports.bind(CSS);
    vi.spyOn(CSS, "supports").mockImplementation((...args: string[]) =>
      args[0] === "field-sizing" ? false : supports(args[0]!, args[1]!),
    );
  }
  await page.viewport(1000, 800);
  const onsubmit = vi.fn();
  const screen = await render(WorkBar, { placeholder: "Ask for anything", onsubmit });
  const field = screen.getByRole("textbox");
  const input = field.element() as HTMLTextAreaElement;
  if (fallback) input.style.setProperty("field-sizing", "fixed");
  const bar = screen.container.querySelector<HTMLElement>(".work-bar")!;
  bar.style.transition = "none";
  bar.style.inlineSize = "600px";
  return { screen, field, input, bar, onsubmit };
}

/** Everything a person could see move when a letter is typed. */
function geometry(input: HTMLTextAreaElement) {
  const rect = input.getBoundingClientRect();
  return {
    height: rect.height,
    width: rect.width,
    top: rect.top,
    bottom: rect.bottom,
    clientWidth: input.clientWidth,
  };
}

test("Work keeps an over-limit message editable and accepts exactly 8192 UTF-8 bytes", async () => {
  const { screen, field, input, bar, onsubmit } = await open();
  const send = screen.getByRole("button", { name: "Send", exact: true });
  const limit = "📄".repeat(2048);
  // Work anchors the bar to the bottom of the canvas.
  const inset = () => bar.getBoundingClientRect().bottom - input.getBoundingClientRect().bottom;
  await field.fill(limit);
  await expect.element(send).toBeEnabled();
  const before = inset();
  await field.fill(limit + "x");
  await userEvent.keyboard("{Enter}");
  expect(onsubmit).not.toHaveBeenCalled();
  expect(input.value).toBe(limit + "x");
  await expect.element(send).toBeDisabled();
  await expect.element(field).toHaveAttribute("aria-invalid", "true");
  const alert = screen.getByRole("alert");
  await expect.element(alert).toBeVisible();
  expect(input.getAttribute("aria-describedby")).toBe(alert.element().id);
  expect(inset()).toBe(before);

  await field.fill("  " + limit + "\n");
  await expect.element(alert).not.toBeInTheDocument();
  await expect.element(send).toBeEnabled();
  await userEvent.keyboard("{Enter}");
  expect(onsubmit).toHaveBeenCalledOnce();
});

test("wrapped text follows the bar's width without another keystroke", async () => {
  const { field, input, bar } = await open();
  await field.fill("A line of text. ".repeat(10));
  await expect.poll(() => input.clientHeight).toBeGreaterThan(34);
  const wideHeight = input.clientHeight;
  bar.style.inlineSize = "320px";
  await expect.poll(() => input.clientHeight).toBeGreaterThan(wideHeight);
  expect(input.clientHeight).toBeLessThan(132);
  expect(input.clientHeight).toBe(input.scrollHeight);
  bar.style.inlineSize = "600px";
  await expect.poll(() => input.clientHeight).toBe(wideHeight);
});

test.each([false, true])(
  "typing never moves the field, at one line or at the cap (measured fallback: %s)",
  async (fallback) => {
    const { screen, field, input, onsubmit } = await open(fallback);
    await field.fill("Short");
    await expect.poll(() => input.clientHeight).toBe(34);
    const rest = geometry(input);

    // Words that stay on the first line cannot shift the field at all.
    await userEvent.keyboard(" words that stay here");
    expect(input.value).toBe("Short words that stay here");
    expect(geometry(input)).toEqual(rest);

    await field.fill("A line of text. ".repeat(10));
    await expect.poll(() => input.clientHeight).toBeGreaterThan(34);
    expect(input.clientHeight).toBeLessThan(132);
    expect(input.clientHeight).toBe(input.scrollHeight);

    // Nor can letters added to a draft already tall enough to scroll.
    const draft = "A short line\n".repeat(12) + "Last line";
    await screen.rerender({ value: draft });
    await expect.poll(() => input.clientHeight).toBe(132);
    await userEvent.keyboard(IS_MAC ? "{Meta>}{ArrowDown}{/Meta}" : "{Control>}{End}{/Control}");
    expect(input.selectionStart).toBe(draft.length);
    input.scrollTop = input.scrollHeight;
    const tall = geometry(input);
    const scrollTop = input.scrollTop;
    await userEvent.keyboard("x");
    await new Promise((resolve) => requestAnimationFrame(resolve));
    expect(input.value).toBe(`${draft}x`);
    expect(geometry(input)).toEqual(tall);
    expect(input.scrollTop).toBe(scrollTop);

    // The scrollbar's gutter is reserved in both states, so crossing the cap
    // cannot narrow the text and reflow it under the caret.
    expect(input.clientWidth).toBe(rest.clientWidth);
    await screen.rerender({ value: "Short" });
    await expect.poll(() => input.clientHeight).toBe(34);
    await userEvent.keyboard("{Enter}");
    expect(onsubmit).toHaveBeenCalledOnce();
    await field.fill("");
    await expect.poll(() => input.clientHeight).toBe(34);
  },
);

test.each([false, true])(
  "typing across the scroll cap preserves width and caret position (measured fallback: %s)",
  async (fallback) => {
    const { field, input } = await open(fallback);
    const prefix = "A short line\n".repeat(4) + "Last";
    const suffix = " line";
    await field.fill(prefix + suffix);
    await expect.poll(() => input.clientHeight).toBeGreaterThan(34);
    expect(input.clientHeight).toBeLessThan(132);
    expect(input.clientHeight).toBe(input.scrollHeight);
    const { width, clientWidth } = geometry(input);
    input.setSelectionRange(prefix.length, prefix.length);

    await userEvent.keyboard("{Shift>}{Enter}{/Shift}x");
    await expect.poll(() => input.clientHeight).toBe(132);
    expect(input.scrollHeight).toBeGreaterThan(input.clientHeight);
    expect(geometry(input)).toMatchObject({ width, clientWidth });
    expect(input.value).toBe(`${prefix}\nx${suffix}`);
    expect(input.selectionStart).toBe(prefix.length + 2);
    expect(input.selectionEnd).toBe(prefix.length + 2);
  },
);
