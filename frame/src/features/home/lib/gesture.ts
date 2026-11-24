import { toCanvas, type Point, type Rect, type Viewport } from "$shared/canvas";

const ORIGIN = { x: 0, y: 0 };
const THRESHOLD = 4;
const PAN_EDGE = 28;
const PAN_STEP = 12;
const ACKNOWLEDGE_CLICK = 500;
const GESTURE_CONTROLS =
  "a, button, input, textarea, select, [contenteditable], [data-desk-no-drag]";

function asRect(a: Point, b: Point): Rect {
  return {
    x: Math.min(a.x, b.x),
    y: Math.min(a.y, b.y),
    width: Math.abs(a.x - b.x),
    height: Math.abs(a.y - b.y),
  };
}

function headOf(target: Element) {
  const node = target.closest<HTMLElement>(".desk-head");
  const stop = target.closest("[data-canvas-stop]");
  const control = target.closest(GESTURE_CONTROLS);
  return node && stop && stop === node.querySelector("[data-canvas-stop]") && !control
    ? node.dataset.id
    : undefined;
}

export function deskGesture(
  root: HTMLElement,
  desk: {
    enabled: () => boolean;
    selecting: () => boolean;
    view: () => Viewport;
    pan: (x: number, y: number) => void;
    start: (id: string) => boolean;
    move: (delta: Point) => void;
    finish: (drop: boolean) => void;
    marquee: (screen: Rect | null) => void;
    pick: (box: Rect) => void;
    click: (id: string, add: boolean) => void;
  },
) {
  type Gesture = {
    pointer: number;
    head?: string;
    client: Point;
    origin: Point;
    at: Point;
    bounds: DOMRect;
    active: boolean;
  };
  let gesture: Gesture | null = null;
  let frame = 0;
  let suppressUntil = 0;
  const client = (event: PointerEvent): Point => ({ x: event.clientX, y: event.clientY });
  const local = (point: Point, box: DOMRect): Point => ({
    x: ((point.x - box.left) * root.clientWidth) / box.width,
    y: ((point.y - box.top) * root.clientHeight) / box.height,
  });
  function down(event: PointerEvent) {
    if (!desk.enabled() || gesture || !event.isPrimary || event.button !== 0) return;
    suppressUntil = 0;
    const target = event.target;
    if (!(target instanceof Element)) return;
    const head = headOf(target);
    if (!head && !(desk.selecting() && target.matches(".svelte-flow__pane"))) return;
    if (head && getComputedStyle(target).userSelect === "text") return;
    const bounds = root.getBoundingClientRect();
    if (!bounds.width || !bounds.height) return;
    const point = client(event);
    const at = local(point, bounds);
    gesture = {
      pointer: event.pointerId,
      head,
      client: point,
      origin: toCanvas(at, ORIGIN, desk.view()),
      at,
      bounds,
      active: false,
    };
  }
  function update(at: Gesture) {
    const view = desk.view();
    if (at.head) {
      const point = toCanvas(at.at, ORIGIN, view);
      desk.move({ x: point.x - at.origin.x, y: point.y - at.origin.y });
    } else {
      const start = { x: at.origin.x * view.zoom + view.x, y: at.origin.y * view.zoom + view.y };
      desk.marquee(asRect(start, at.at));
    }
  }
  function draw() {
    frame = 0;
    if (!gesture?.active) return;
    if (gesture.head) {
      const { x, y } = gesture.at;
      const pan = (point: number, edge: number) =>
        ((Math.max(0, Math.min(PAN_EDGE, PAN_EDGE - point)) -
          Math.max(0, Math.min(PAN_EDGE, point - edge + PAN_EDGE))) *
          PAN_STEP) /
        PAN_EDGE;
      const dx = pan(x, root.clientWidth);
      const dy = pan(y, root.clientHeight);
      if (dx || dy) {
        desk.pan(dx, dy);
        frame = requestAnimationFrame(draw);
      }
    }
    update(gesture);
  }
  function move(event: PointerEvent) {
    if (!gesture || gesture.pointer !== event.pointerId) return;
    if (!gesture.active) {
      const distance = Math.hypot(
        event.clientX - gesture.client.x,
        event.clientY - gesture.client.y,
      );
      if (distance < THRESHOLD) return;
      if (gesture.head && !desk.start(gesture.head)) {
        gesture = null;
        return;
      }
      gesture.active = true;
      if (event.isTrusted) root.setPointerCapture(event.pointerId);
    }
    event.preventDefault();
    gesture.at = local(client(event), gesture.bounds);
    if (!frame) frame = requestAnimationFrame(draw);
  }
  function end(drop: boolean, event?: PointerEvent) {
    const at = gesture;
    if (!at || (event && at.pointer !== event.pointerId)) return;
    gesture = null;
    cancelAnimationFrame(frame);
    frame = 0;
    if (!at.active) return;
    if (drop && event) {
      at.at = local(client(event), at.bounds);
      update(at);
      suppressUntil = performance.now() + ACKNOWLEDGE_CLICK;
    }
    if (root.hasPointerCapture(at.pointer)) root.releasePointerCapture(at.pointer);
    if (at.head) desk.finish(drop);
    else {
      desk.marquee(null);
      if (drop) desk.pick(asRect(at.origin, toCanvas(at.at, ORIGIN, desk.view())));
    }
  }
  const up = (event: PointerEvent) => end(true, event);
  const cancel = (event: PointerEvent) => end(false, event);
  const blur = () => end(false);
  function click(event: MouseEvent) {
    if (event.detail && performance.now() < suppressUntil) {
      suppressUntil = 0;
      event.preventDefault();
      event.stopPropagation();
      return;
    }
    if (!desk.enabled() || !desk.selecting() || !(event.target instanceof Element)) return;
    const head = headOf(event.target);
    if (head) desk.click(head, event.shiftKey);
  }
  const listens = new AbortController();
  const { signal } = listens;
  root.addEventListener("pointerdown", down, { capture: true, signal });
  root.addEventListener("click", click, { capture: true, signal });
  root.addEventListener("lostpointercapture", cancel, { signal });
  window.addEventListener("pointermove", move, { capture: true, passive: false, signal });
  window.addEventListener("pointerup", up, { capture: true, signal });
  window.addEventListener("pointercancel", cancel, { capture: true, signal });
  window.addEventListener("blur", blur, { signal });
  return () => {
    listens.abort();
    blur();
  };
}
