import "$styles/global.css";
import { afterEach, expect, test, vi } from "vitest";
import { createRawSnippet, flushSync } from "svelte";
import { page } from "vitest/browser";
import { render } from "vitest-browser-svelte";
import { emitNativeEvent } from "$shared/testing/native-events";
import { tabFixture, revision, spaceFixture } from "$shared/testing/fixtures";
import { tabs } from "$domain/tabs";
import { surface } from "$domain/surface";
import { preferences } from "$domain/preferences";
import { loadNewTab } from "$features/newtab";
import { adoptMode } from "$session/sidebar-mode.svelte";
import { retryImage } from "$session/newtab-background.svelte";
import Shell from "../Shell.svelte";

vi.mock("$shared/platform", () => ({ IS_WINDOWS: true, IS_MAC: false }));
const caption = vi.hoisted(() => ({ shown: false, replay: vi.fn() }));
const CAPTION_HEIGHT = 32;
const CAPTION_DURATION = 220;

function moveCaption(shown: boolean, duration = CAPTION_DURATION) {
  caption.shown = shown;
  window.dispatchEvent(
    new CustomEvent("zephium:caption", { detail: { shown, height: CAPTION_HEIGHT, duration } }),
  );
}

vi.mock("$domain/resources", async (original) => ({
  ...(await original<Record<string, unknown>>()),
  mediaUrl: () => "/src/shared/sky/assets/sky-day.avif",
}));
vi.mock("$shared/ipc/bindings", async () => {
  const { mockBindings } = await import("$shared/testing/bindings");
  return mockBindings({
    captionReplay: async () => {
      caption.replay();
      moveCaption(caption.shown, 0);
    },
    pagePermissionCardHost: async () => {},
    deskCall: async () => ({ kind: "listed", desks: [], next: null, selected: null, held: 0 }),
    tabsBootstrap: async () => {},
    settingGet: async () => null,
    sidebarSetWidth: async () => {},
    sidebarSetHidden: async () => {},
    blockerStats: async () => ({ status: "ok", data: { today: 0, last7Days: 0, days: [] } }),
    timeCall: async () => ({ kind: "focus_days", days: [] }),
  });
});
afterEach(() => {
  caption.shown = false;
  caption.replay.mockClear();
  adoptMode("default");
  surface.dispose();
  tabs.dispose();
  preferences.dispose();
  retryImage();
  delete document.documentElement.dataset.material;
});

test("the Desk's Settings entry stays clear of a caption revealed before the Desk mounts", async () => {
  await page.viewport(900, 640);
  await preferences.init();
  await surface.init();
  await tabs.init();
  const fresh = tabFixture({ id: "tab", url: null, title: "", home: true });
  const items = {
    profile: { id: "00000000000000000000000901", name: "Personal", kind: "default" as const },
    spaces: [spaceFixture("space", "Home")],
    active_space_id: "space",
    nodes: [],
    split_group: null,
    projection_revision: revision(20),
    tabs: [
      { ...fresh, home: false, url: "https://example.com", projection_revision: revision(20) },
    ],
    active: fresh.id,
    home: true,
  };
  emitNativeEvent("itemsChanged", items);
  const screen = await render(Shell);
  const desk = screen.getByRole("region", { name: "Desk", exact: true });
  await expect.element(desk).not.toBeInTheDocument();
  moveCaption(true);
  emitNativeEvent("itemsChanged", {
    ...items,
    projection_revision: revision(21),
    tabs: [{ ...fresh, projection_revision: revision(21) }],
  });
  await expect.element(desk).toBeVisible();
  const tools = screen.getByRole("button", { name: "Tools — Personal", exact: true });
  await tools.click();
  const settings = screen.getByRole("menuitem", { name: "Settings", exact: true });
  await expect.element(settings).toBeVisible();
  const settingsTop = () => settings.element().getBoundingClientRect().top;
  const toolsTop = () => tools.element().getBoundingClientRect().top;
  const shown = toolsTop();
  expect(settingsTop()).toBeGreaterThanOrEqual(CAPTION_HEIGHT);
  expect(caption.replay).not.toHaveBeenCalled();
  flushSync(() => moveCaption(false));
  expect(toolsTop()).toBe(shown);
  await expect.element(settings).toBeVisible();
  expect(settingsTop()).toBeGreaterThanOrEqual(CAPTION_HEIGHT);
});

test("the Classic New Tab control replays a caption revealed before mount and follows later changes", async () => {
  await preferences.init();
  moveCaption(true);
  const { default: NewTab } = await loadNewTab();
  const screen = await render(NewTab, {
    search: createRawSnippet(() => ({ render: () => '<input aria-label="Search" />' })),
    oncustomize: () => {},
  });
  screen.container.style.cssText = "inline-size:900px;block-size:640px";
  const control = () => screen.container.querySelector<HTMLElement>(".newtab .control")!;
  await expect.poll(() => control()?.style.translate).toMatch(/^0(?:px)? [1-9]\d*(?:\.\d+)?px$/u);
  expect(caption.replay).toHaveBeenCalledTimes(1);
  expect(control().style.transitionDuration).toBe("0ms");
  moveCaption(false);
  await expect.poll(() => control().style.translate).toMatch(/^0(?:px)?(?: 0(?:px)?)?$/u);
  expect(control().style.transitionDuration).toBe(`${CAPTION_DURATION}ms`);
});

test("the window takes no light from the new tab; a failed picture falls back to the plain page", async () => {
  await preferences.init();
  await surface.init();
  await tabs.init();
  const projection = revision(22);
  const fresh = tabFixture({ id: "tab", url: null, title: "", projection_revision: projection });
  emitNativeEvent("itemsChanged", {
    profile: { id: "00000000000000000000000901", name: "Personal", kind: "default" },
    spaces: [spaceFixture("space", "Home")],
    active_space_id: "space",
    nodes: [],
    split_group: null,
    projection_revision: projection,
    tabs: [fresh],
    active: fresh.id,
    home: false,
  });
  emitNativeEvent("uiCommand", "preference.ui.newtab-tasks=false");
  adoptMode("hidden");
  document.documentElement.dataset.material = "mica";
  const screen = await render(Shell);
  await expect.element(screen.getByRole("region", { name: "New tab", exact: true })).toBeVisible();
  const sidebar = () => screen.container.querySelector<HTMLElement>(".browser-sidebar")!;
  await expect.poll(() => screen.container.querySelector(".newtab.plain")).not.toBeNull();
  expect(screen.container.querySelector(".sky-light")).toBeNull();
  expect(sidebar().style.getPropertyValue("--sidebar-frost")).toBe("");
  emitNativeEvent("uiCommand", `preference.ui.newtab-image=${"a".repeat(64)}`);
  emitNativeEvent("uiCommand", "preference.ui.newtab-background=image");
  await expect.poll(() => screen.container.querySelector(".newtab img")).not.toBeNull();
  expect(sidebar().style.getPropertyValue("--sidebar-frost")).toBe("");
  expect(document.documentElement.dataset.material).toBe("mica");
  screen.container.querySelector(".newtab img")!.dispatchEvent(new Event("error"));
  await expect.poll(() => screen.container.querySelector(".newtab.plain")).not.toBeNull();
  expect(screen.container.querySelector(".sky-light")).toBeNull();
  expect(document.documentElement.dataset.material).toBe("mica");
});
