import "$styles/global.css";
import { afterEach, expect, test } from "vitest";
import { render } from "vitest-browser-svelte";
import { page, userEvent } from "vitest/browser";
import Select from "../Select.svelte";

afterEach(async () => {
  if (document.querySelector('.ui-select-menu[data-state="open"]'))
    await userEvent.keyboard("{Escape}");
  await expect.poll(() => document.querySelector(".ui-select-menu")).toBeNull();
  document.body.style.removeProperty("padding");
});

const options = ["Small", "Medium", "Large", "Extra large"].map((label) => ({
  value: label.toLowerCase(),
  label,
}));

test("an owned value stays selected until its owner accepts a change", async () => {
  await page.viewport(640, 480);
  document.body.style.padding = "200px 160px";
  const values: string[] = [];
  const screen = await render(Select, {
    label: "Size",
    options,
    value: "large",
    onchange: (next) => values.push(next),
  });
  const button = screen.getByRole("button", { name: "Size" });
  (button.element() as HTMLButtonElement).focus();
  for (const attempt of [1, 2]) {
    await expect.element(button).toHaveFocus();
    await userEvent.keyboard("{Enter}");
    const current = page.getByRole("option", { name: "Large", exact: true });
    await expect.element(current).toHaveAttribute("aria-selected", "true");
    await userEvent.keyboard("{Home}");
    const small = page.getByRole("option", { name: "Small", exact: true });
    await expect.element(small).toHaveAttribute("data-highlighted");
    await userEvent.keyboard("{Enter}");
    await expect.element(current).not.toBeInTheDocument();
    expect(values).toHaveLength(attempt);
    expect(values.at(-1)).toBe("small");
    expect(button.element().textContent?.trim()).toBe("Large");
  }
  await screen.rerender({ value: "small" });
  await expect.element(button).toHaveTextContent("Small");
});

test("the chosen row opens over the trigger, its label on the trigger's", async () => {
  await page.viewport(640, 480);
  document.body.style.padding = "200px 160px";
  const screen = await render(Select, { label: "Size", options, value: "large" });
  const trigger = screen.getByRole("button", { name: "Size" }).element() as HTMLElement;
  await screen.getByRole("button", { name: "Size" }).click();
  const row = page.getByRole("option", { name: "Large", exact: true });
  await expect.element(row).toBeVisible();
  await new Promise((done) => setTimeout(done, 400));
  const at = trigger.getBoundingClientRect();
  const on = (row.element() as HTMLElement).getBoundingClientRect();
  expect(Math.abs(on.top + on.height / 2 - (at.top + at.height / 2))).toBeLessThan(2);
  const menu = document.querySelector<HTMLElement>(".ui-select-menu");
  expect(menu).not.toBeNull();
  expect(getComputedStyle(menu!).direction).toBe("ltr");
  await page.screenshot({ path: "../../../../../../target/look/select/popup.png" });
});

test("a select opened in a right-to-left layout reads that way", async () => {
  const root = document.documentElement;
  root.dir = "rtl";
  try {
    await page.viewport(640, 480);
    const screen = await render(Select, { label: "Size", options, value: "large" });
    await screen.getByRole("button", { name: "Size" }).click();
    await expect.element(page.getByRole("option", { name: "Large", exact: true })).toBeVisible();
    const menu = document.querySelector<HTMLElement>(".ui-select-menu");
    expect(menu).not.toBeNull();
    expect(getComputedStyle(menu!).direction).toBe("rtl");
  } finally {
    root.dir = "";
  }
});

test.each(["ltr", "rtl"])("a wide menu stays on screen at the %s trailing edge", async (dir) => {
  const root = document.documentElement;
  const before = root.dir;
  root.dir = dir;
  try {
    await page.viewport(520, 360);
    const long = { value: "custom", label: "Use the same language as the operating system" };
    const screen = await render(Select, {
      label: "Size",
      options: [...options, long],
      value: "medium",
    });
    Object.assign(screen.container.style, {
      position: "fixed",
      insetInlineEnd: "4px",
      top: "120px",
      width: "144px",
    });
    const trigger = screen.getByRole("button", { name: "Size" });
    await trigger.click();
    const item = page.getByRole("option", { name: long.label });
    await expect.element(item).toBeVisible();
    const menu = document.querySelector<HTMLElement>(".ui-select-menu")!;
    await Promise.all(menu.getAnimations().map((effect) => effect.finished));
    const box = menu.getBoundingClientRect();
    expect(box.left).toBeGreaterThanOrEqual(11);
    expect(box.right).toBeLessThanOrEqual(window.innerWidth - 11);
    expect(box.width).toBeGreaterThan(trigger.element().getBoundingClientRect().width);
    await item.click();
    await expect.element(trigger).toHaveTextContent(long.label);
    await expect.element(item).not.toBeInTheDocument();
  } finally {
    root.dir = before;
  }
});

test("a tall list keeps the selected item inside a narrow window", async () => {
  await page.viewport(344, 286);
  const items = Array.from({ length: 32 }, (_, i) => ({ value: String(i), label: "Option " + i }));
  items[2]!.label = "x".repeat(140);
  const screen = await render(Select, { label: "Size", options: items, value: "30" });
  Object.assign(screen.container.style, {
    position: "fixed",
    right: "12px",
    bottom: "16px",
    width: "146px",
  });
  const trigger = screen.getByRole("button", { name: "Size" });
  await trigger.click();
  const item = page.getByRole("option", { name: "Option 30", exact: true });
  await expect.element(item).toBeVisible();
  const menu = document.querySelector<HTMLElement>(".ui-select-menu")!;
  await Promise.all(menu.getAnimations().map((effect) => effect.finished));
  const box = menu.getBoundingClientRect();
  const row = item.element().getBoundingClientRect();
  expect(box.left).toBeGreaterThanOrEqual(11);
  expect(box.right).toBeLessThanOrEqual(window.innerWidth - 11);
  expect(box.top).toBeGreaterThanOrEqual(11);
  expect(box.bottom).toBeLessThanOrEqual(window.innerHeight - 11);
  expect(row.top).toBeGreaterThanOrEqual(box.top);
  expect(row.bottom).toBeLessThanOrEqual(box.bottom);
  const list = menu.querySelector(".ui-menu-viewport")!;
  expect(list.scrollWidth).toBeLessThanOrEqual(list.clientWidth + 1);
  await userEvent.keyboard("{Escape}");
  await expect.element(item).not.toBeInTheDocument();
});
