import "$styles/global.css";
import { createRawSnippet } from "svelte";
import { expect, test } from "vitest";
import { render } from "vitest-browser-svelte";
import { page, userEvent } from "vitest/browser";
import WorkCanvas from "../components/WorkCanvas.svelte";
import type { CanvasItem } from "../lib/canvas-model";

const note = (id: string, title: string): CanvasItem => ({
  id,
  type: "note",
  title,
  kind: "Notes",
  detail: "",
  status: "",
});

test("the zoom is a quiet level: it fits the view, and 1 goes back to actual size", async () => {
  await page.viewport(1200, 800);
  const screen = await render(WorkCanvas, {
    items: [note("a", "Alpha"), note("b", "Beta")],
    links: [],
    authoritative: new Set(["a", "b"]),
    initialView: {
      positions: { a: { x: 0, y: 0 }, b: { x: 2600, y: 1800 } },
      viewport: { x: 0, y: 0, zoom: 1 },
    },
    oninspect: () => {},
  });
  screen.container.style.width = "1200px";
  screen.container.style.height = "800px";
  const capsule = screen.getByRole("group", { name: "Canvas controls" });
  const level = capsule.getByRole("button", { name: "Fit view" });
  await expect.element(level).toHaveTextContent("100%");
  // The pointer tools are gone: panning is the default, Shift draws a marquee.
  expect(screen.container.textContent).not.toContain("Select (V)");
  // Pinch and the keys zoom; the edge carries only the level.
  expect(capsule.element().querySelectorAll("button")).toHaveLength(1);
  await level.click();
  await expect.poll(() => level.element().textContent).not.toBe("100%");
  const beta = () => screen.getByText("Beta", { exact: true }).element().getBoundingClientRect();
  await expect.poll(() => beta().right).toBeLessThanOrEqual(1200);
  await expect.poll(() => beta().bottom).toBeLessThanOrEqual(800);
  await userEvent.keyboard("1");
  await expect.poll(() => level.element().textContent).toBe("100%");
  await screen.unmount();
});

const draw = createRawSnippet(() => ({ render: () => "<div></div>" }));

test("whole-desk Fit follows a card that moves as saved blocks load, then settles", async () => {
  await page.viewport(1200, 800);
  const viewport = { x: 0, y: 0, zoom: 1 };
  const positions = { request: { x: 0, y: 0 }, answer: { x: 420, y: 100 } };
  const items = [note("request", "Request"), note("answer", "Answer")];
  let saved: typeof viewport | undefined;
  let api: { fit: () => void } | undefined;
  const screen = await render(WorkCanvas, {
    items,
    links: [],
    deskLayout: true,
    initialView: { positions, viewport },
    authoritative: new Set(["request", "answer"]),
    oninspect: () => {},
    expose: (next) => (api = next),
    oncamerasettle: (view, persist) => {
      if (persist) saved = view;
    },
  });
  screen.container.style.height = "600px";
  // On a desk the level reads Actual size since 69163c625; the island and the desk key ask for Fit.
  await expect
    .element(screen.getByRole("button", { name: "Actual size, 100%" }))
    .toBeInTheDocument();
  await expect.poll(() => api).toBeDefined();
  api!.fit();
  await screen.rerender({
    initialView: { positions: { ...positions, answer: { x: 420, y: 1800 } }, viewport },
  });
  await expect.poll(() => saved?.zoom ?? 1).toBeLessThan(1);
  const host = screen.container.getBoundingClientRect();
  for (const id of ["request", "answer"]) {
    const card = screen.container.querySelector(`.svelte-flow__node[data-id="${id}"]`)!;
    const rect = card.getBoundingClientRect();
    expect(rect.top).toBeGreaterThanOrEqual(host.top);
    expect(rect.bottom).toBeLessThanOrEqual(host.bottom);
  }
  await screen.unmount();
});

const group = (id: string, height: number, open: boolean) => ({
  id,
  label: id,
  box: { x: 0, y: 0, width: 900, height },
  head: { x: 0, y: height / 2 - 32, width: 220, height: 64 },
  ...(open ? { map: { born: true } } : {}),
  stops: [],
  draggable: false,
  draw,
  place: async () => false,
  tidy: async () => false,
});
const searchItem = (id: string, height: number, open: boolean): CanvasItem => ({
  id,
  type: "note",
  title: id,
  kind: "",
  detail: "",
  status: "",
  size: { width: 900, height },
  search: group(id, height, open),
});

test("fit frames the open map, not every chip on the desk", async () => {
  await page.viewport(1200, 800);
  document.documentElement.dataset.reduceMotion = "true";
  const item = searchItem;
  const screen = await render(WorkCanvas, {
    items: [item("map", 480, true), item("chip", 48, false), item("far", 48, false)],
    links: [],
    authoritative: new Set<string>(),
    initialView: {
      positions: { map: { x: 0, y: 0 }, chip: { x: 0, y: 2400 }, far: { x: 0, y: 5200 } },
      viewport: { x: 0, y: 0, zoom: 1 },
    },
    oninspect: () => {},
  });
  screen.container.style.width = "1200px";
  screen.container.style.height = "800px";
  const level = screen
    .getByRole("group", { name: "Canvas controls" })
    .getByRole("button", { name: "Fit view" });
  const node = (id: string) =>
    screen.container.querySelector(`.svelte-flow__node[data-id="${id}"]`)!.getBoundingClientRect();
  const host = screen.container.getBoundingClientRect();
  await level.click();
  await expect.poll(() => Math.round(node("map").left - host.left)).toBe(48);
  await expect.poll(() => Math.round(node("map").top + 240 - host.top)).toBe((48 + 800 - 24) / 2);
  expect(level.element().textContent).toBe("100%");
  document.documentElement.dataset.reduceMotion = "false";
  await screen.unmount();
});

test("a chip opened into its map is framed like a map arriving", async () => {
  await page.viewport(1200, 800);
  document.documentElement.dataset.reduceMotion = "true";
  let api: { revealSearch: (id: string) => boolean } | undefined;
  const screen = await render(WorkCanvas, {
    items: [searchItem("chip", 48, false)],
    links: [],
    authoritative: new Set<string>(),
    initialView: { positions: { chip: { x: 0, y: 1800 } }, viewport: { x: 0, y: 0, zoom: 1 } },
    oninspect: () => {},
    expose: (next) => (api = next),
  });
  screen.container.style.width = "1200px";
  screen.container.style.height = "800px";
  await expect.poll(() => api).toBeDefined();
  await new Promise((done) => setTimeout(done, 300));
  expect(api!.revealSearch("chip")).toBe(true);
  await screen.rerender({ items: [searchItem("chip", 480, true)] });
  const host = screen.container.getBoundingClientRect();
  const node = () =>
    screen.container.querySelector('.svelte-flow__node[data-id="chip"]')!.getBoundingClientRect();
  await expect.poll(() => Math.round(node().left - host.left)).toBe(48);
  await expect.poll(() => Math.round(node().top + 240 - host.top)).toBe((48 + 800 - 24) / 2);
  document.documentElement.dataset.reduceMotion = "false";
  await screen.unmount();
});

test("a search requested before its group arrives cannot replay over a later pan", async () => {
  await page.viewport(1000, 700);
  let api: { revealSearch: (id: string) => boolean } | undefined;
  let camera = { x: 32, y: 64, zoom: 1 };
  let saved = false;
  const first = searchItem("first", 48, false);
  const screen = await render(WorkCanvas, {
    items: [first],
    links: [],
    deskLayout: true,
    authoritative: new Set<string>(),
    initialView: {
      positions: { first: { x: 0, y: 0 }, later: { x: 900, y: 1800 } },
      viewport: camera,
    },
    oninspect: () => {},
    expose: (value) => (api = value),
    onviewport: (view) => (camera = view),
    oncamerasettle: (_, persist) => {
      if (persist) saved = true;
    },
  });
  screen.container.style.height = "600px";
  await expect.poll(() => screen.container.querySelector(".svelte-flow__pane")).not.toBeNull();
  expect(api!.revealSearch("later")).toBe(true);
  screen.container
    .querySelector(".svelte-flow__pane")!
    .dispatchEvent(
      new WheelEvent("wheel", { bubbles: true, cancelable: true, deltaX: 20, deltaY: 44 }),
    );
  await expect.poll(() => saved).toBe(true);
  expect(camera).toEqual({ x: 12, y: 20, zoom: 1 });
  await screen.rerender({ items: [first, searchItem("later", 480, true)] });
  await expect.poll(() => screen.container.querySelector('[data-id="later"]')).not.toBeNull();
  expect(camera).toEqual({ x: 12, y: 20, zoom: 1 });
  await screen.unmount();
});
