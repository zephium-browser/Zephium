import { afterEach, expect, test, vi } from "vitest";
import { page } from "vitest/browser";
import { render } from "vitest-browser-svelte";
import { flushSync } from "svelte";
import "$styles/global.css";
import type { SidebarNodeView } from "$shared/ipc/bindings";
import { emitNativeEvent } from "$shared/testing/native-events";
import { revision, tabFixture } from "$shared/testing/fixtures";
import { surface } from "$domain/surface";
import { tabs } from "$domain/tabs";
import * as launch from "$session/motion.svelte";
import * as sidebar from "$session/sidebar-mode.svelte";
import * as tools from "$session/tools.svelte";
import Shell from "../Shell.svelte";

vi.mock("$shared/ipc/bindings", async () => {
  const { mockBindings } = await import("$shared/testing/bindings");
  return mockBindings({
    pagePermissionCardHost: async () => {},
    tabsBootstrap: async () => {},
    sidebarSetHidden: async () => {},
    sidebarPeek: async () => {},
    sidebarSetWidth: async () => {},
    sidebarResize: async () => false,
    sidebarResizeGuide: async () => true,
    settingSet: async () => ({ accepted: true, operation_id: null }),
  });
});

afterEach(() => {
  tools.close();
  sidebar.setMode("default");
  surface.dispose();
  tabs.dispose();
});

const open = ["a", "b", "c"].map((id) => tabFixture({ id, title: `Tab ${id}` }));

async function shell() {
  await page.viewport(900, 700);
  launch.dispose();
  await surface.init();
  await tabs.init();
  const nodes: SidebarNodeView[] = open.map((tab) => ({
    id: tab.id,
    parent_id: null,
    section: "today",
    kind: { type: "tab", tab_id: tab.id },
  }));
  emitNativeEvent("itemsChanged", {
    projection_revision: revision(Date.now()),
    profile: null,
    spaces: [],
    active_space_id: null,
    nodes,
    tabs: open,
    active: "a",
    split_group: null,
  });
  flushSync();
  return render(Shell);
}

test("collapsing carries every mark into the rail and lets the list go as a ghost", async () => {
  await shell();
  sidebar.setMode("compact");
  flushSync();

  // The column's width travels rather than jumps, so the page area beside it
  // moves with the change instead of re-centring in one frame.
  const aside = document.querySelector<HTMLElement>(".browser-sidebar")!;
  expect(aside.dataset.reshaping).toBe("true");
  expect(
    aside
      .getAnimations()
      .some((animation) => (animation as CSSTransition).transitionProperty === "width"),
  ).toBe(true);

  const ghosts = document.querySelectorAll<HTMLElement>(
    ".sidebar-columns > .sidebar-browser-column[aria-hidden='true']",
  );
  expect(ghosts).toHaveLength(1);
  const ghost = ghosts[0]!;
  expect(ghost.inert).toBe(true);
  // Native resolves the address and every tab through these; the ghost must
  // be invisible to it.
  expect(ghost.querySelector("[data-zephium-address], [data-zephium-tab-id]")).toBeNull();
  expect(document.querySelectorAll("[data-zephium-address]")).toHaveLength(1);

  const rail = document.querySelector<HTMLElement>(
    ".sidebar-columns > .sidebar-browser-column:not([aria-hidden])",
  )!;
  for (const id of ["a", "b", "c"]) {
    const item = rail.querySelector<HTMLElement>(`[data-motion-key="tab:${id}"]`)!;
    expect(item.getAnimations().length).toBeGreaterThan(0);
  }
  await expect.poll(() => ghost.isConnected, { timeout: 2000 }).toBe(false);
});

test("expanding carries the rail back out into the list", async () => {
  await shell();
  sidebar.setMode("compact");
  flushSync();
  await new Promise((resolve) => setTimeout(resolve, 500));

  sidebar.setMode("default");
  flushSync();
  const list = document.querySelector<HTMLElement>(
    ".sidebar-columns > .sidebar-browser-column:not([aria-hidden])",
  )!;
  const row = list.querySelector<HTMLElement>(`[data-motion-key="tab:b"]`)!;
  expect(row.getAnimations().length).toBeGreaterThan(0);
  // The name is new to this shape and follows its mark in.
  expect(row.querySelector(".tab-label")!.getAnimations().length).toBeGreaterThan(0);
});

test("nothing in the new shape moves again when the change of shape ends", async () => {
  await shell();
  sidebar.setMode("compact");
  flushSync();
  const rail = document.querySelector<HTMLElement>(
    ".sidebar-columns > .sidebar-browser-column:not([aria-hidden])",
  )!;
  // Layout positions: offsets ignore the transforms a flight is drawn with.
  const top = (element: HTMLElement) => {
    let y = 0;
    for (let node: HTMLElement | null = element; node; node = node.offsetParent as HTMLElement) {
      y += node.offsetTop;
    }
    return y;
  };
  const resting = () =>
    [...rail.querySelectorAll<HTMLElement>("[data-motion-key], footer.dock")].map(top);
  const during = resting();
  const dock = rail.querySelector<HTMLElement>("footer.dock")!.getBoundingClientRect();
  const profile = rail
    .querySelector<HTMLElement>(".toolbar > :last-child")!
    .getBoundingClientRect();
  // The dock keeps to the foot of the column throughout, just above the profile.
  expect(dock.bottom).toBeLessThanOrEqual(profile.top);
  expect(profile.top - dock.bottom).toBeLessThan(12);

  await expect
    .poll(() => document.querySelector(".browser-sidebar")!.getAttribute("data-reshaping"), {
      timeout: 2000,
    })
    .toBe("false");
  expect(resting()).toEqual(during);
});

const ghosts = () =>
  document.querySelectorAll(".sidebar-columns > .sidebar-browser-column[aria-hidden='true']");
const moving = (root: Element) =>
  [...root.querySelectorAll<HTMLElement>("[data-motion-key]")].filter((mark) =>
    mark
      .getAnimations()
      .some(
        (animation) =>
          !(animation instanceof CSSAnimation) && !(animation instanceof CSSTransition),
      ),
  );

test("a tool takes the sidebar's place in one move: no ghost, no row in flight", async () => {
  await shell();
  tools.open("notes");
  flushSync();

  expect(ghosts()).toHaveLength(0);
  const column = document.querySelector(".sidebar-browser-column[data-folded]")!;
  expect(moving(column)).toHaveLength(0);
  const rail = column.querySelector<HTMLElement>(".toolbar-rail")!;
  const fades = rail.getAnimations();
  expect(fades).toHaveLength(1);
  const frames = (fades[0]!.effect as KeyframeEffect).getKeyframes();
  expect(
    frames.every((frame) => frame.transform === undefined && frame.translate === undefined),
  ).toBe(true);

  tools.close();
  flushSync();
  expect(ghosts()).toHaveLength(0);
  const list = document.querySelector(".sidebar-browser-column:not([data-folded])")!;
  expect(moving(list)).toHaveLength(0);
  expect(list.querySelector<HTMLElement>(":scope > .side")!.getAnimations()).toHaveLength(1);
});

test("under reduced motion a tool's coming and going is a short fade", async () => {
  document.documentElement.dataset.reduceMotion = "true";
  try {
    await shell();
    tools.open("notes");
    flushSync();
    expect(ghosts()).toHaveLength(0);
    const rail = document.querySelector<HTMLElement>(".toolbar-rail")!;
    const [fade] = rail.getAnimations();
    expect((fade!.effect as KeyframeEffect).getTiming().duration).toBeLessThan(200);
  } finally {
    delete document.documentElement.dataset.reduceMotion;
  }
});
