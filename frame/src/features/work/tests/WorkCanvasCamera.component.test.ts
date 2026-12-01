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
