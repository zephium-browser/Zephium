import { afterEach, expect, test, vi } from "vitest";
import { render } from "vitest-browser-svelte";
import { MIN_EXPANDED_WIDTH } from "$session/sidebar-mode.svelte";
import "$styles/global.css";
import PinnedExtensions from "../components/PinnedExtensions.svelte";
import { pinnedButtonAnchor } from "../lib/button-anchor";
import { openButtonMenu } from "../lib/button-menu";

const native = vi.hoisted(() => ({
  actions: [] as unknown[],
  pinned: [] as string[],
  invoke: vi.fn(async (..._args: unknown[]) => {}),
}));
vi.mock("../lib/button-anchor", async (importOriginal) => {
  const actual = await importOriginal<typeof import("../lib/button-anchor")>();
  return { pinnedButtonAnchor: vi.fn(actual.pinnedButtonAnchor) };
});
vi.mock("../lib/button-menu", () => ({ openButtonMenu: vi.fn() }));
vi.mock("$domain/webext", () => ({
  webext: {
    byInstall: (install: string) => ({
      name: `Extension ${install}`,
      pinned: native.pinned.includes(install),
    }),
  },
}));
vi.mock("$domain/tabs", () => ({
  tabs: { profile: () => ({ id: "profile" }), activeId: () => "tab" },
}));
vi.mock("$domain/extensions", () => ({
  extensions: {
    activeActions: () => native.actions,
    isInvoking: () => false,
    invoke: native.invoke,
    menu: vi.fn(),
  },
}));

const action = (id: string) => ({
  runtime: { install_id: id, generation: "g" },
  revision: "r1",
  label: `Extension ${id}`,
  badge: id === "a" ? "3" : "",
  unread_badge: false,
  enabled: true,
  presents_popup: true,
  icon_rgba_base64: null,
});

afterEach(() => vi.clearAllMocks());

test("three pins fit beside New tab at the minimum expanded sidebar width", async () => {
  native.actions = ["a", "b", "c"].map(action);
  native.pinned = ["a", "b", "c"];
  const screen = await render(PinnedExtensions);
  const sidebar = screen.container;
  sidebar.style.cssText = `display: flex; gap: 2px; inline-size: ${MIN_EXPANDED_WIDTH}px;`;
  const newTab = document.createElement("button");
  newTab.textContent = "New tab";
  newTab.style.cssText = "inline-size: 100%; min-inline-size: 0;";
  sidebar.prepend(newTab);

  const row = sidebar.querySelector<HTMLElement>(".pins")!;
  const rowBounds = row.getBoundingClientRect();
  const buttons = row.querySelectorAll("button");
  expect(buttons).toHaveLength(3);
  expect(rowBounds.right).toBeLessThanOrEqual(sidebar.getBoundingClientRect().right);
  for (const button of buttons) {
    const bounds = button.getBoundingClientRect();
    expect(bounds.left).toBeGreaterThanOrEqual(rowBounds.left);
    expect(bounds.right).toBeLessThanOrEqual(rowBounds.right);
  }
});

test("a vertical wheel reveals a hidden pin and the pin can be invoked", async () => {
  native.actions = ["a", "b", "c", "d", "e", "f", "g"].map(action);
  native.pinned = ["a", "c", "d", "e", "f", "g"];
  const screen = await render(PinnedExtensions);
  screen.container.style.inlineSize = "96px";
  const row = screen.container.querySelector<HTMLElement>(".pins")!;
  expect(row.scrollWidth).toBeGreaterThan(row.clientWidth);
  const buttons = screen.container.querySelectorAll("button[data-pinned-extension]");
  expect([...buttons].map((button) => button.getAttribute("data-pinned-extension"))).toEqual([
    "a",
    "c",
    "d",
    "e",
    "f",
    "g",
  ]);
  await expect.element(screen.getByRole("button", { name: "Extension a" })).toHaveTextContent("3");
  const last = screen.getByRole("button", { name: "Extension g" });
  const rowBounds = row.getBoundingClientRect();
  expect(last.element().getBoundingClientRect().left).toBeGreaterThanOrEqual(rowBounds.right);
  const wheel = new WheelEvent("wheel", {
    bubbles: true,
    cancelable: true,
    deltaMode: WheelEvent.DOM_DELTA_LINE,
    deltaY: 8,
  });
  buttons[0]!.dispatchEvent(wheel);
  expect(wheel.defaultPrevented).toBe(true);
  const revealed = last.element().getBoundingClientRect();
  expect(revealed.left).toBeGreaterThanOrEqual(rowBounds.left);
  expect(revealed.right).toBeLessThanOrEqual(rowBounds.right);
  await last.click();
  expect(native.invoke).toHaveBeenCalledExactlyOnceWith(
    "profile",
    "tab",
    native.actions[6],
    expect.any(DOMRect),
  );
});

test("nothing pinned draws nothing", async () => {
  native.actions = [action("a")];
  native.pinned = [];
  const screen = await render(PinnedExtensions);
  expect(screen.container.querySelector(".pins")).toBeNull();
});

test("a fully clipped pin cannot be invoked or open its menu", async () => {
  native.actions = [action("a")];
  native.pinned = ["a"];
  const screen = await render(PinnedExtensions);
  const button = screen.getByRole("button", { name: "Extension a" }).element();
  vi.mocked(pinnedButtonAnchor).mockReturnValueOnce(null).mockReturnValueOnce(null);

  button.dispatchEvent(new MouseEvent("click", { bubbles: true }));
  expect(native.invoke).not.toHaveBeenCalled();

  const contextMenu = new MouseEvent("contextmenu", { bubbles: true, cancelable: true });
  button.dispatchEvent(contextMenu);
  expect(contextMenu.defaultPrevented).toBe(true);
  expect(openButtonMenu).not.toHaveBeenCalled();
});
