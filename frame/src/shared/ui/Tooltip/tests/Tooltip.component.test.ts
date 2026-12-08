import { afterEach, expect, test } from "vitest";
import { render } from "vitest-browser-svelte";
import { page, userEvent } from "vitest/browser";
import TooltipHost from "./TooltipHost.svelte";

const tip = () => document.querySelector<HTMLElement>(".ui-tooltip:popover-open");
const wait = (ms: number) => new Promise((done) => setTimeout(done, ms));

afterEach(async () => {
  delete document.documentElement.dataset.reduceMotion;
  await page.viewport(1200, 800);
});

test("an icon button says its name and key after a pause, not at once", async () => {
  await page.viewport(1200, 800);
  const screen = await render(TooltipHost);
  const back = screen.getByRole("button", { name: "Back" });

  await back.hover();
  await wait(200);
  expect(tip()).toBeNull();
  await expect.poll(() => tip()?.textContent?.replace(/\s+/gu, " ").trim()).toBe("Back ⌘[");
  // The name is the button's own; the tooltip does not say it twice.
  expect(back.element().getAttribute("aria-describedby")).toBeNull();
  expect(back.element().hasAttribute("title")).toBe(false);
});

test("moving to a neighbour carries the tooltip over at once", async () => {
  await page.viewport(1200, 800);
  const screen = await render(TooltipHost);
  await screen.getByRole("button", { name: "Back" }).hover();
  await expect.poll(() => tip()?.textContent).toContain("Back");

  await screen.getByRole("button", { name: "Forward" }).hover();
  await wait(60);
  expect(tip()?.textContent).toContain("Forward");
  expect(tip()?.textContent).toContain("Ctrl");
});

test("keyboard focus shows the tooltip and Escape puts it away", async () => {
  await page.viewport(1200, 800);
  const screen = await render(TooltipHost);
  await screen.getByRole("textbox", { name: "Elsewhere" }).hover();
  // WebKit leaves buttons out of the Tab order; a key, then focus, is the keyboard's way in.
  await userEvent.keyboard("{Shift}");
  (screen.getByRole("button", { name: "Spread" }).element() as HTMLElement).focus();
  await expect.poll(() => tip()?.textContent).toContain("Spread this page");
  expect(tip()?.dataset.side).toBe("right");

  let spent: boolean | null = null;
  const hear = (event: KeyboardEvent) => (spent = event.defaultPrevented);
  document.addEventListener("keydown", hear);
  await userEvent.keyboard("{Escape}");
  document.removeEventListener("keydown", hear);
  await expect.poll(() => tip()).toBeNull();
  // Whatever else Escape closes still hears it.
  expect(spent).toBe(false);
});

test("a click puts the tooltip away", async () => {
  await page.viewport(1200, 800);
  const screen = await render(TooltipHost);
  const back = screen.getByRole("button", { name: "Back" });
  await back.hover();
  await expect.poll(() => tip()).not.toBeNull();
  await back.click();
  await expect.poll(() => tip()).toBeNull();
});

test("a disabled control stays disabled", async () => {
  await page.viewport(1200, 800);
  const screen = await render(TooltipHost);
  await expect.element(screen.getByRole("button", { name: "Close" })).toBeDisabled();
});

test("reduced motion only fades the tooltip", async () => {
  await page.viewport(1200, 800);
  document.documentElement.dataset.reduceMotion = "true";
  const screen = await render(TooltipHost);
  await screen.getByRole("button", { name: "Back" }).hover();
  await expect.poll(() => tip()).not.toBeNull();
  expect(getComputedStyle(tip()!).animationName).toMatch(/ui-tooltip-fade$/u);
});

test("a column too narrow to draw in hands the name to the system instead", async () => {
  await page.viewport(160, 600);
  const screen = await render(TooltipHost);
  const back = screen.getByRole("button", { name: "Back" });
  await expect.element(back).toHaveAttribute("title", "Back (⌘[)");
  await expect
    .element(screen.getByRole("button", { name: "Forward" }))
    .toHaveAttribute("title", "Forward (Ctrl+])");
  await back.hover();
  await wait(700);
  expect(tip()).toBeNull();
});

test("without a layer the control is still named and works", async () => {
  await page.viewport(1200, 800);
  const screen = await render(TooltipHost, { layer: false });
  const back = screen.getByRole("button", { name: "Back" });
  await back.hover();
  await wait(700);
  expect(tip()).toBeNull();
  expect(back.element().hasAttribute("title")).toBe(false);
});

test("a bare icon control drawn without the kit is still named by the one tooltip", async () => {
  await page.viewport(1200, 800);
  const screen = await render(TooltipHost);
  const reload = screen.getByTestId("reload");
  const pin = screen.getByRole("button", { name: "Pin to desk" });
  await pin.hover();
  await wait(200);
  expect(tip()).toBeNull();
  await expect.poll(() => tip()?.textContent?.trim()).toBe("Pin to desk");

  // Its neighbour takes over at once, and a title is held aside meanwhile.
  await reload.hover();
  await wait(60);
  expect(tip()?.textContent?.trim()).toBe("Reload this page");
  expect(reload.element().hasAttribute("title")).toBe(false);

  // Words name themselves; an opted-out control stays quiet.
  await screen.getByRole("button", { name: "Words" }).hover();
  await expect.poll(() => tip()).toBeNull();
  await expect.element(reload).toHaveAttribute("title", "Reload this page");
  await screen.getByRole("button", { name: "Quiet" }).hover();
  await wait(700);
  expect(tip()).toBeNull();

  // In a vertical column the tooltip opens beside it.
  await screen.getByRole("button", { name: "Upright" }).hover();
  await expect.poll(() => tip()?.dataset.side).toBe("right");
});

test("at the window's corner the tooltip turns inward and stays inside", async () => {
  await page.viewport(1200, 800);
  await render(TooltipHost);
  const edge = Object.assign(document.createElement("button"), { type: "button" });
  edge.setAttribute("aria-label", "In the corner");
  edge.style.cssText = "position: fixed; right: 0; bottom: 0; inline-size: 24px; block-size: 24px;";
  document.body.append(edge);
  try {
    await userEvent.hover(edge);
    await expect.poll(() => tip()?.dataset.side).toBe("top");
    const box = tip()!.getBoundingClientRect();
    expect(box.right).toBeLessThanOrEqual(1200 - 8);
    expect(box.bottom).toBeLessThanOrEqual(800 - 8);
  } finally {
    edge.remove();
  }
});
