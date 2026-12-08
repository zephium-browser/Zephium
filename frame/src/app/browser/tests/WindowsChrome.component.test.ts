import "$styles/global.css";
import { afterEach, expect, test, vi } from "vitest";
import { render } from "vitest-browser-svelte";
import { surface } from "$domain/surface";
import { emitNativeEvent } from "$shared/testing/native-events";
import { tabs } from "$domain/tabs";
import * as tools from "$session/tools.svelte";
import Shell from "../Shell.svelte";

vi.mock("$shared/platform", () => ({ IS_MAC: false, IS_WINDOWS: true }));
vi.mock("$shared/ipc/bindings", async () => {
  const { mockBindings } = await import("$shared/testing/bindings");
  return mockBindings({
    pagePermissionCardHost: async () => {},
    tabsBootstrap: async () => {},
    sidebarSetHidden: async () => {},
    sidebarPeek: async () => {},
    sidebarSetWidth: async () => {},
  });
});

afterEach(() => {
  tools.close();
  surface.dispose();
  tabs.dispose();
  document.documentElement.removeAttribute("data-material");
});

test("acrylic retains its color wash through the transparent material reset", () => {
  const root = document.documentElement;
  root.setAttribute("data-material", "acrylic");
  const acrylic = getComputedStyle(document.body).backgroundColor;
  expect(acrylic).not.toBe("rgba(0, 0, 0, 0)");
  expect(acrylic).toMatch(/(?:0\.28|28%)/);
  root.setAttribute("data-theme", "dark");
  expect(getComputedStyle(document.body).backgroundColor).toMatch(/(?:0\.52|52%)/);
  root.removeAttribute("data-theme");
  root.setAttribute("data-material", "mica");
  expect(getComputedStyle(document.body).backgroundColor).toMatch(/(?:0\.2\b|20%)/);
  root.setAttribute("data-material", "vibrancy");
  expect(getComputedStyle(document.body).backgroundColor).toBe("rgba(0, 0, 0, 0)");
  root.setAttribute("data-material", "none");
  expect(getComputedStyle(document.body).backgroundColor).not.toBe("rgba(0, 0, 0, 0)");
});

// Settings takes the whole column with its own search at the top since 918dd5f3d.
test("the Windows Settings column keeps search at the top without reserving a page title band", async () => {
  await surface.init();
  await tabs.init();
  const screen = await render(Shell);
  emitNativeEvent("uiCommand", "browser.settings");
  const search = screen.getByRole("searchbox", { name: "Search settings", exact: true });
  await expect.element(search).toBeVisible();
  const column = screen.container.querySelector(".sidebar-settings-column")!;
  const field = (await search.element()).getBoundingClientRect();
  expect(field.top - column.getBoundingClientRect().top).toBeLessThan(64);
  expect(screen.container.querySelector(".title-band")).toBeNull();
  const stage = screen.container.querySelector(".stage-column")!;
  expect(stage.getBoundingClientRect().top).toBe(8);
});
