import "$styles/global.css";
import { expect, test } from "vitest";
import { page, userEvent } from "vitest/browser";
import { render } from "vitest-browser-svelte";
import type { MenuEntry } from "../Menu.svelte";
import Host from "./MenuMaterialHost.svelte";

const entries: MenuEntry[] = [
  {
    kind: "submenu",
    label: "More",
    entries: [{ kind: "item", id: "more-one", label: "One" }],
  },
];

test("a menu in a right-to-left layout reads and opens that way", async () => {
  const root = document.documentElement;
  root.dir = "rtl";
  try {
    await render(Host, { entries });
    await page.getByRole("button", { name: "Actions", exact: true }).click();
    const panel = document.querySelector<HTMLElement>('.ui-menu[data-state="open"]');
    expect(panel).not.toBeNull();
    expect(getComputedStyle(panel!).direction).toBe("rtl");

    await userEvent.keyboard("{ArrowDown}");
    await expect.element(page.getByRole("menuitem", { name: "More" })).toHaveFocus();

    // The submenu opens toward the reading direction, so the left arrow is
    // the one that reaches it and the right arrow is the one that leaves it.
    await userEvent.keyboard("{ArrowRight}");
    expect(document.querySelector("[data-dropdown-menu-sub-content]")).toBeNull();
    await userEvent.keyboard("{ArrowLeft}");
    await expect.element(page.getByRole("menuitem", { name: "One" })).toBeVisible();
  } finally {
    root.dir = "";
  }
});

test("a menu in a left-to-right layout still opens its submenu with the right arrow", async () => {
  await render(Host, { entries });
  await page.getByRole("button", { name: "Actions", exact: true }).click();

  await userEvent.keyboard("{ArrowDown}");
  await expect.element(page.getByRole("menuitem", { name: "More" })).toHaveFocus();

  await userEvent.keyboard("{ArrowRight}");
  await expect.element(page.getByRole("menuitem", { name: "One" })).toBeVisible();
});
