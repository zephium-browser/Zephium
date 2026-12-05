import "$styles/global.css";
import { expect, test, vi } from "vitest";
import { render } from "vitest-browser-svelte";
import { page, userEvent } from "vitest/browser";
import { setPointerTool } from "../lib/pointer-tool.svelte";
import WorkCanvas from "../components/WorkCanvas.svelte";
import type { CanvasItem } from "../lib/canvas-model";

const request = (id: string, title: string): CanvasItem => ({
  id,
  type: "request",
  kind: "",
  title,
  detail: "",
  status: "",
  size: { width: 320, height: 80 },
});

test("a request just sent stands in the middle of what can be seen, clear of the island and the composer", async () => {
  await page.viewport(1200, 800);
  document.documentElement.dataset.reduceMotion = "true";
  const first = request("first", "Plan my trip");
  const screen = await render(WorkCanvas, {
    items: [first],
    links: [],
    authoritative: new Set<string>(),
    initialView: {
      positions: { first: { x: 0, y: 0 }, second: { x: 0, y: 1400 } },
      viewport: { x: 40, y: 40, zoom: 1 },
    },
    fitTopInset: 56,
    fitBottomInset: 160,
    oninspect: vi.fn(),
  });
  screen.container.style.width = "1200px";
  screen.container.style.height = "800px";
  await new Promise((done) => setTimeout(done, 300));
  await screen.rerender({ items: [first, request("second", "Now the flights")] });
  const card = () =>
    screen.container.querySelector('.svelte-flow__node[data-id="second"]')?.getBoundingClientRect();
  const host = screen.container.getBoundingClientRect();
  await expect
    .poll(() => {
      const rect = card();
      return rect ? Math.round(rect.top + rect.height / 2 - host.top) : null;
    })
    .toBe(Math.round(56 + (800 - 160 - 56) / 2));
  const rect = card()!;
  expect(Math.round(rect.left + rect.width / 2 - host.left)).toBe(600);
  document.documentElement.dataset.reduceMotion = "false";
  await screen.unmount();
});

test("the live desk camera leads persistence, and no camera native saved moves it", async () => {
  const view = { x: 80, y: 120, zoom: 0.75 };
  const initialView = { positions: { note: { x: 0, y: 0 } }, viewport: view };
  const onviewport = vi.fn();
  const oncamerasettle = vi.fn();
  const screen = await render(WorkCanvas, {
    items: [request("note", "Research")],
    links: [],
    authoritative: new Set<string>(),
    deskLayout: true,
    initialView,
    viewRevision: "4",
    onviewport,
    oncamerasettle,
    oninspect: vi.fn(),
  });
  screen.container.style.height = "600px";
  await expect.poll(() => onviewport.mock.lastCall?.[0]).toEqual(view);
  await expect.poll(() => screen.container.querySelector(".svelte-flow__pane")).not.toBeNull();
  const pane = screen.container.querySelector(".svelte-flow__pane")!;
  pane.dispatchEvent(
    new WheelEvent("wheel", { bubbles: true, cancelable: true, deltaX: 24, deltaY: 50 }),
  );
  const panned = { ...view, x: 56, y: 70 };
  await expect.poll(() => onviewport.mock.lastCall?.[0]).toEqual(panned);
  expect(oncamerasettle.mock.calls.some(([, persist]) => persist)).toBe(false);
  await screen.rerender({ remoteView: { sequence: 1, revision: "5", view: initialView } });
  screen.container.style.height = "650px";
  await expect.poll(() => oncamerasettle.mock.lastCall).toEqual([panned, true]);
  expect(onviewport.mock.lastCall?.[0]).toEqual(panned);
  await screen.rerender({ remoteView: { sequence: 2, revision: "5", view: initialView } });
  expect(onviewport.mock.lastCall?.[0]).toEqual(panned);
  await screen.rerender({ remoteView: { sequence: 3, revision: "6", view: initialView } });
  await new Promise((done) => setTimeout(done, 300));
  expect(onviewport.mock.lastCall?.[0]).toEqual(panned);
  await screen.unmount();
});

test("a canvas that is not a desk admits the next saved camera once the person is still", async () => {
  const view = { x: 80, y: 120, zoom: 0.75 };
  const initialView = { positions: { note: { x: 0, y: 0 } }, viewport: view };
  const onviewport = vi.fn();
  const screen = await render(WorkCanvas, {
    items: [request("note", "Research")],
    links: [],
    authoritative: new Set<string>(),
    initialView,
    viewRevision: "4",
    onviewport,
    oninspect: vi.fn(),
  });
  screen.container.style.height = "600px";
  await expect.poll(() => onviewport.mock.lastCall?.[0]).toEqual(view);
  const saved = { ...initialView, viewport: { x: 10, y: 20, zoom: 1 } };
  await screen.rerender({ remoteView: { sequence: 1, revision: "5", view: saved } });
  await expect.poll(() => onviewport.mock.lastCall?.[0]).toEqual(saved.viewport);
  await screen.unmount();
});

test("modified wheel and WebKit pinch keep the world point under the cursor", async () => {
  const view = { x: 90, y: 120, zoom: 1 };
  const onviewport = vi.fn();
  const onzooming = vi.fn();
  const screen = await render(WorkCanvas, {
    items: [request("note", "Research")],
    links: [],
    authoritative: new Set<string>(),
    deskLayout: true,
    initialView: { positions: {}, viewport: view },
    onviewport,
    onzooming,
    oninspect: vi.fn(),
  });
  screen.container.style.height = "600px";
  await expect.poll(() => screen.container.querySelector(".svelte-flow__pane")).not.toBeNull();
  const host = screen.container.querySelector<HTMLElement>(".work-canvas")!;
  const rect = host.getBoundingClientRect();
  const pointer = { clientX: rect.left + 300, clientY: rect.top + 200 };
  const anchored = () => {
    const next = onviewport.mock.lastCall![0];
    expect((300 - next.x) / next.zoom).toBeCloseTo(300 - view.x);
    expect((200 - next.y) / next.zoom).toBeCloseTo(200 - view.y);
  };
  host.dispatchEvent(
    new WheelEvent("wheel", {
      ...pointer,
      bubbles: true,
      cancelable: true,
      ctrlKey: true,
      deltaY: -10,
    }),
  );
  await expect.poll(() => onviewport.mock.lastCall?.[0].zoom).toBeGreaterThan(1);
  anchored();
  const from = onviewport.mock.lastCall![0].zoom;
  const gesture = (name: string, scale: number) =>
    host.dispatchEvent(Object.assign(new Event(name, { cancelable: true }), pointer, { scale }));
  gesture("gesturestart", 1);
  gesture("gesturechange", 1.25);
  gesture("gestureend", 1.25);
  await expect.poll(() => onviewport.mock.lastCall?.[0].zoom).toBeCloseTo(from * 1.25);
  anchored();
  await expect.poll(() => onzooming.mock.lastCall).toEqual([false]);
  await screen.unmount();
});

test("Space-drag in the select tool pans the desk and releases the camera", async () => {
  setPointerTool("select");
  const view = { x: 30, y: 120, zoom: 1 };
  const settle = vi.fn();
  const screen = await render(WorkCanvas, {
    items: [request("note", "Research")],
    links: [],
    deskLayout: true,
    initialView: { positions: {}, viewport: view },
    authoritative: new Set<string>(),
    oninspect: vi.fn(),
    oncamerasettle: settle,
  });
  try {
    screen.container.style.height = "600px";
    await expect.poll(() => screen.container.querySelector(".svelte-flow__pane")).not.toBeNull();
    const pane = screen.container.querySelector<HTMLElement>(".svelte-flow__pane")!;
    const event = (type: string, x: number, y: number) =>
      new MouseEvent(type, {
        view: window,
        bubbles: true,
        cancelable: true,
        clientX: x,
        clientY: y,
        buttons: type === "mouseup" ? 0 : 1,
      });
    await userEvent.keyboard("[Space>]");
    pane.dispatchEvent(event("mousedown", 260, 400));
    window.dispatchEvent(event("mousemove", 305, 380));
    window.dispatchEvent(event("mouseup", 305, 380));
    await expect.poll(() => settle.mock.lastCall).toEqual([{ x: 75, y: 100, zoom: 1 }, true]);
  } finally {
    await userEvent.keyboard("[/Space]");
    setPointerTool("hand");
    await screen.unmount();
  }
});

const note = (id: string, title: string): CanvasItem => ({
  id,
  type: "note",
  title,
  kind: "Notes",
  detail: "",
  status: "",
});

type Bring = {
  bring: (
    target: string | { x: number; y: number; width: number; height: number },
    since?: number,
  ) => Promise<boolean>;
  moves: () => number;
};

async function bringCanvas() {
  await page.viewport(1200, 800);
  let api: Bring | undefined;
  const positions = {
    first: { x: 0, y: 0 },
    late: { x: 1700, y: 1100 },
    later: { x: -1400, y: 900 },
  };
  const screen = await render(WorkCanvas, {
    items: [note("first", "Plan")],
    links: [],
    authoritative: new Set<string>(),
    deskLayout: true,
    initialView: { positions, viewport: { x: 40, y: 80, zoom: 0.75 } },
    fitTopInset: 120,
    fitBottomInset: 160,
    expose: (next: Bring) => (api = next),
    oninspect: vi.fn(),
  });
  screen.container.style.width = "1200px";
  screen.container.style.height = "800px";
  await expect.poll(() => api).toBeDefined();
  await expect.poll(() => screen.container.querySelector(".svelte-flow__pane")).not.toBeNull();
  await new Promise((done) => setTimeout(done, 300));
  const host = () => screen.container.getBoundingClientRect();
  const drawn = (id: string) => {
    const rect = screen.container
      .querySelector(`.svelte-flow__node[data-id="${id}"]`)
      ?.getBoundingClientRect();
    const origin = host();
    return rect
      ? {
          left: rect.left - origin.left,
          top: rect.top - origin.top,
          right: rect.right - origin.left,
          bottom: rect.bottom - origin.top,
          width: rect.width,
        }
      : null;
  };
  const inRoom = (id: string) => {
    const rect = drawn(id);
    return (
      !!rect && rect.left >= 0 && rect.right <= 1200 && rect.top >= 120 && rect.bottom <= 800 - 160
    );
  };
  return { screen, api: () => api!, drawn, inRoom };
}

test("bring waits for a new card to be placed and measured, then pans it between the field and the island at the person's zoom", async () => {
  document.documentElement.dataset.reduceMotion = "true";
  const { screen, api, drawn, inRoom } = await bringCanvas();
  const width = drawn("first")!.width;
  const since = api().moves();
  const brought = api().bring("late", since);
  await new Promise((done) => setTimeout(done, 200));
  await screen.rerender({ items: [note("first", "Plan"), note("late", "Flights")] });
  expect(await brought).toBe(true);
  await expect.poll(() => inRoom("late")).toBe(true);
  expect(drawn("late")!.width).toBeCloseTo(width, 0);
  // Already in view, nothing moves.
  const still = drawn("late");
  expect(await api().bring("late")).toBe(true);
  await new Promise((done) => setTimeout(done, 100));
  expect(drawn("late")).toEqual(still);
  // With motion, one glide brings the next.
  document.documentElement.dataset.reduceMotion = "false";
  const next = api().bring("later");
  await screen.rerender({
    items: [note("first", "Plan"), note("late", "Flights"), note("later", "Hotels")],
  });
  expect(await next).toBe(true);
  await expect.poll(() => inRoom("later"), { timeout: 2000 }).toBe(true);
  expect(drawn("later")!.width).toBeCloseTo(width, 0);
  expect(await api().bring("never")).toBe(false);
  await screen.unmount();
});

test("bring yields to a camera the person moved after the request", async () => {
  document.documentElement.dataset.reduceMotion = "true";
  const { screen, api, drawn, inRoom } = await bringCanvas();
  const since = api().moves();
  const brought = api().bring("late", since);
  screen.container
    .querySelector(".svelte-flow__pane")!
    .dispatchEvent(
      new WheelEvent("wheel", { bubbles: true, cancelable: true, deltaX: 30, deltaY: 60 }),
    );
  await expect.poll(() => api().moves()).toBeGreaterThan(since);
  await screen.rerender({ items: [note("first", "Plan"), note("late", "Flights")] });
  expect(await brought).toBe(false);
  await new Promise((done) => setTimeout(done, 300));
  expect(drawn("late") === null || !inRoom("late")).toBe(true);
  // A request sent as the person's move settles comes into view once it has.
  expect(await api().bring("late", api().moves())).toBe(true);
  await expect.poll(() => inRoom("late")).toBe(true);
  document.documentElement.dataset.reduceMotion = "false";
  await screen.unmount();
});
