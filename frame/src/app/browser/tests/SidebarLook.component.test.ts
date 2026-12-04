import { expect, test, vi } from "vitest";
import { page } from "vitest/browser";
import { render } from "vitest-browser-svelte";
import SidebarLook from "./SidebarLook.svelte";

vi.mock("$shared/ipc/bindings", async () => {
  const { mockBindings } = await import("$shared/testing/bindings");
  return mockBindings({
    runCommand: vi.fn(async () => ({ accepted: true, operation_id: null })),
    sidebarSetHidden: async () => {},
    sidebarPeek: async () => {},
    sidebarSetWidth: vi.fn(async () => undefined),
    sidebarResize: async () => false,
    sidebarResizeGuide: async () => true,
  });
});

// A rendered reference for the column's resting shape, in both themes and
// both widths: the toolbar beside the sidebar, and folded, beside nothing.
test("the toolbar and the sidebar at rest", async () => {
  const screen = await render(SidebarLook);
  await page.viewport(420, 700);
  document.documentElement.dataset.theme = "dark";
  await page
    .elementLocator(screen.container)
    .screenshot({ path: "../../../../../target/sidebar-dark.png" });
  document.documentElement.dataset.theme = "light";
  await page
    .elementLocator(screen.container)
    .screenshot({ path: "../../../../../target/sidebar-light.png" });
  // Kept sites stay one row, however many there are.
  const row = screen.container.querySelector<HTMLElement>(".dock-row")!;
  expect(getComputedStyle(row).gridAutoFlow).toBe("column");
  const tools = [...screen.container.querySelectorAll(".tool-strip button")];
  expect(tools.map((button) => button.getAttribute("aria-label"))).toEqual([
    "Tasks",
    "Automations",
    "Notes",
    "Time & Focus",
    "Downloads",
  ]);
});

test("folded, the toolbar keeps the pages and kept apps as icons, and the profile opens its menu", async () => {
  const screen = await render(SidebarLook, { props: { compact: true } });
  await page.viewport(420, 700);
  document.documentElement.dataset.theme = "dark";
  await page
    .elementLocator(screen.container)
    .screenshot({ path: "../../../../../target/rail-dark.png" });
  expect(screen.container.querySelectorAll(".rail-item[aria-label]").length).toBeGreaterThan(4);
  await screen.getByRole("button", { name: /^Tools/ }).click();
  for (const name of ["Zephium Cloud", "History", "Bookmarks", "Settings"])
    await expect.element(page.getByRole("menuitem", { name, exact: true })).toBeVisible();
  await page.screenshot({ path: "../../../../../target/rail-profile-menu.png" });
});
