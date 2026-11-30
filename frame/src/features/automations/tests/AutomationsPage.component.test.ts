import { afterEach, expect, test, vi } from "vitest";
import { page, userEvent } from "vitest/browser";
import { render } from "vitest-browser-svelte";
import "$styles/global.css";
import AutomationsPage from "../components/AutomationsPage.svelte";

afterEach(() => {
  document.body.replaceChildren();
  delete document.documentElement.dataset.theme;
});

test("a template fills the ask, and Build says it is coming while nothing builds", async () => {
  const onback = vi.fn();
  await render(AutomationsPage, { onback });
  const field = page.getByRole("textbox", { name: "Ask Zephium to build an automation" });
  await expect.element(page.getByRole("button", { name: "Build" })).toBeDisabled();
  for (const category of ["Watch", "Research", "Reports", "Your day", "Dev"])
    await expect.element(page.getByRole("heading", { name: category, exact: true })).toBeVisible();
  await expect.element(page.getByText("No automations yet.", { exact: false })).toBeVisible();

  await page.getByRole("button", { name: /Morning brief/ }).click();
  await expect.element(field).toHaveFocus();
  await expect
    .element(field)
    .toHaveValue("Each morning, put what waits on me and today’s tasks in one place.");
  await page.getByRole("button", { name: "Build" }).click();
  await expect
    .element(page.getByText("Building automations arrives soon.", { exact: false }))
    .toBeVisible();
  await expect
    .element(field)
    .toHaveValue("Each morning, put what waits on me and today’s tasks in one place.");
  await page.getByRole("button", { name: "Back" }).click();
  expect(onback).toHaveBeenCalledOnce();
});

test("with a builder the words go to it, and blank words go nowhere", async () => {
  const onbuild = vi.fn();
  await render(AutomationsPage, { onback: () => {}, onbuild });
  const field = page.getByRole("textbox", { name: "Ask Zephium to build an automation" });
  await field.fill("   ");
  await userEvent.keyboard("{Enter}");
  expect(onbuild).not.toHaveBeenCalled();
  await field.fill("Watch the Lisbon flight price");
  await userEvent.keyboard("{Enter}");
  expect(onbuild).toHaveBeenCalledExactlyOnceWith("Watch the Lisbon flight price");
});

for (const theme of ["light", "dark"] as const)
  test(`the Automations page, ${theme}`, async () => {
    document.documentElement.dataset.theme = theme;
    await page.viewport(960, 900);
    document.body.style.background = "var(--color-page)";
    await render(AutomationsPage, { onback: () => {} });
    await new Promise((resolve) => setTimeout(resolve, 200));
    await page.screenshot({
      path: `../../../../../target/look/left-side/automations-${theme}.png`,
    });
  });
