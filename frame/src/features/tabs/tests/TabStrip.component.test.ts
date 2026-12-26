import "$styles/global.css";
import { afterEach, expect, test, vi } from "vitest";
import { page, userEvent } from "vitest/browser";
import { render } from "vitest-browser-svelte";
import { flushSync } from "svelte";
import { tabs } from "$domain/tabs";
import { adoptMode } from "$session/sidebar-mode.svelte";
import { IS_WINDOWS } from "$shared/platform";
import { emitNativeEvent } from "$shared/testing/native-events";
import { revision, tabFixture } from "$shared/testing/fixtures";
import TabStrip from "../components/TabStrip.svelte";

const native = vi.hoisted(() => ({ close: vi.fn(), open: vi.fn(), menu: vi.fn() }));
vi.mock("$shared/platform", () => ({
  IS_WINDOWS: import.meta.env.VITE_SIDEBAR_WINDOWS === "true",
  IS_MAC: import.meta.env.VITE_SIDEBAR_WINDOWS !== "true",
}));
vi.mock("$shared/ipc/bindings", async () => {
  const { mockBindings } = await import("$shared/testing/bindings");
  const ok = async () => ({ accepted: true, operation_id: null });
  return mockBindings({
    tabsBootstrap: async () => {},
    tabsClose: native.close.mockImplementation(ok),
    tabsOpen: native.open.mockImplementation(ok),
    tabMenuPopup: native.menu.mockResolvedValue(undefined),
    sidebarSetHidden: async () => {},
    sidebarSetWidth: async () => {},
  });
});

let projection = 100;
function project(ids: string[], active: string) {
  emitNativeEvent("itemsChanged", {
    projection_revision: revision(++projection),
    profile: null,
    spaces: [],
    active_space_id: null,
    nodes: ids.map((id) => ({
      id,
      parent_id: null,
      section: id === "Pinned" ? "pinned" : "today",
      kind: { type: "tab", tab_id: id },
    })),
    tabs: ids.map((id) =>
      tabFixture({ id, title: id, url: id === "Blank" ? null : "https://example.test/" }),
    ),
    active,
    split_group: null,
  });
  flushSync();
}

async function strip(ids: string[], active = ids[0]!) {
  await page.viewport(900, 480);
  await tabs.init();
  project(ids, active);
  const onSelect = vi.fn();
  const switcher = vi.fn();
  const screen = await render(TabStrip, {
    onSelect,
    switcher,
    closable: new Set(ids.filter((id) => id !== "Pinned")),
  });
  const button = (name: string) => screen.getByRole("button", { name, exact: true });
  const list = screen.container.querySelector("ul")!;
  return { screen, button, onSelect, switcher, list };
}

afterEach(() => {
  adoptMode("default");
  tabs.dispose();
  vi.clearAllMocks();
});

test("actions target their own tab and leave the current one to native", async () => {
  const { button, onSelect } = await strip(["Pinned", "Alpha", "Beta"], "Beta");
  await button("Alpha").click();
  expect(onSelect).toHaveBeenCalledExactlyOnceWith("Alpha");
  await expect.element(button("Beta")).toHaveAttribute("aria-current", "page");
  await userEvent.click(button("Alpha"), { button: "right" });
  expect(native.menu.mock.calls.at(-1)?.[0]).toBe("Alpha");
  await userEvent.click(button("Pinned"), { button: "middle" });
  expect(button("Close Pinned").elements()).toHaveLength(0);
  expect(native.close).not.toHaveBeenCalled();
  await userEvent.click(button("Alpha"), { button: "middle" });
  await button("Close Beta").click();
  expect(native.close.mock.calls).toEqual([["Alpha"], ["Beta"]]);
  await button("New tab").click();
  expect(native.open).toHaveBeenCalledOnce();
  expect(onSelect).toHaveBeenCalledOnce();
});

test("a lone empty tab has no close action", async () => {
  const { button } = await strip(["Blank"]);
  expect(button("Close Blank").elements()).toHaveLength(0);
  await userEvent.click(button("Blank"), { button: "middle" });
  expect(native.close).not.toHaveBeenCalled();
});

test("arrow keys move focus, and a confirmed close returns it to the active tab", async () => {
  const { button, onSelect, screen } = await strip(["Alpha", "Beta", "Gamma"]);
  (button("Alpha").element() as HTMLButtonElement).focus();
  await userEvent.keyboard("{ArrowLeft}");
  await expect.element(button("Gamma")).toHaveFocus();
  await userEvent.keyboard("{Home}{ArrowRight}");
  await expect.element(button("Beta")).toHaveFocus();
  screen.container.dir = "rtl";
  await userEvent.keyboard("{ArrowLeft}");
  await expect.element(button("Gamma")).toHaveFocus();
  expect(onSelect).not.toHaveBeenCalled();
  await userEvent.keyboard("{Enter}");
  expect(onSelect).toHaveBeenCalledExactlyOnceWith("Gamma");
  (button("Close Gamma").element() as HTMLButtonElement).focus();
  await userEvent.keyboard("{Enter}");
  expect(native.close).toHaveBeenCalledExactlyOnceWith("Gamma");
  await expect.element(button("Close Gamma")).toHaveFocus();
  project(["Alpha", "Beta"], "Beta");
  await expect.element(button("Beta")).toHaveFocus();
});

test("overflow keeps the current tab reachable and leaves zoom gestures alone", async () => {
  const ids = Array.from({ length: 24 }, (_, index) => "Page " + (index + 1));
  const { list, button } = await strip(ids);
  const visible = (name: string) => {
    const rect = button(name).element().getBoundingClientRect();
    const box = list.getBoundingClientRect();
    return rect.left >= box.left - 1 && rect.right <= box.right + 1;
  };
  expect(list.scrollWidth).toBeGreaterThan(list.clientWidth);
  const wheel = (ctrlKey: boolean) =>
    list.dispatchEvent(
      new WheelEvent("wheel", { bubbles: true, cancelable: true, deltaY: 120, ctrlKey }),
    );
  expect(wheel(true)).toBe(true);
  expect(wheel(false)).toBe(false);
  expect(list.scrollLeft).toBeGreaterThan(0);
  project(ids, "Page 24");
  await expect.poll(() => visible("Page 24")).toBe(true);
  await page.viewport(380, 480);
  await expect.poll(() => visible("Page 24")).toBe(true);
  expect(document.documentElement.scrollWidth).toBeLessThanOrEqual(window.innerWidth);
});

test("closing the active tab from the sidebar reveals its same-index successor", async () => {
  const ids = Array.from({ length: 20 }, (_, i) => "Page " + (i + 1));
  const { button, list } = await strip(ids);
  await expect.poll(() => list.scrollWidth).toBeGreaterThan(list.clientWidth);
  list.scrollLeft = list.scrollWidth;
  const left = () => button("Page 2").element().getBoundingClientRect().left;
  expect(left()).toBeLessThan(list.getBoundingClientRect().left);

  project(ids.slice(1), "Page 2");
  await expect.element(button("Page 2")).toHaveAttribute("aria-current", "page");
  await expect.poll(left).toBeGreaterThanOrEqual(list.getBoundingClientRect().left - 1);
});

test("the strip clears the window controls and offers a switcher when space runs out", async () => {
  adoptMode("hidden");
  const { button, screen, switcher } = await strip(["Alpha", "Beta"]);
  const first = button("Alpha").element().getBoundingClientRect();
  const add = button("New tab").element().getBoundingClientRect();
  if (IS_WINDOWS) expect(add.right).toBeLessThanOrEqual(window.innerWidth - 138);
  else expect(first.left).toBeGreaterThanOrEqual(60);
  screen.container.style.width = IS_WINDOWS ? "204px" : "172px";
  await expect.element(button("All tabs (2)")).toBeVisible();
  await button("All tabs (2)").click();
  expect(switcher).toHaveBeenCalledOnce();
});
