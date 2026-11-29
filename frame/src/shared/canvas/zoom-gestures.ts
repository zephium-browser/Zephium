import type { Viewport } from "./camera";
import { wheelFactor, zoomAt, type ZoomRange } from "./zoom";

type GestureEvent = UIEvent & { scale: number; clientX: number; clientY: number };

export type ZoomGesturePorts = {
  view: () => Viewport;
  range: ZoomRange;
  /** Sets the view at once; called at most once a frame. */
  apply: (next: Viewport) => void;
  /** The person started zooming: anything the canvas was doing by itself stops. */
  started?: () => void;
  /** Whether a ⌘ wheel zooms too, as on macOS. */
  meta: boolean;
};

/** A gesture's rect is read once and kept while events keep coming this close together. */
const IDLE_MS = 160;

/**
 * Zooms the canvas under `element` by Ctrl (⌘ on macOS) and the wheel, a
 * trackpad pinch read as either the wheel or WebKit's gesture events,
 * anchored where the pointer is. Events are folded into one change a frame.
 */
export function zoomGestures(element: HTMLElement, ports: ZoomGesturePorts): () => void {
  let rect: DOMRect | null = null;
  let idle: ReturnType<typeof setTimeout> | undefined;
  let frame = 0;
  let factor = 1;
  let target = 0;
  let anchorX = 0;
  let anchorY = 0;
  let pinchFrom = 0;

  const held = () => {
    clearTimeout(idle);
    idle = setTimeout(() => (rect = null), IDLE_MS);
    if (rect) return rect;
    ports.started?.();
    rect = element.getBoundingClientRect();
    return rect;
  };
  const flush = () => {
    frame = 0;
    const view = ports.view();
    const zoom = target > 0 ? target : view.zoom * factor;
    factor = 1;
    target = 0;
    const next = zoomAt(view, zoom, { x: anchorX, y: anchorY }, ports.range);
    if (next !== view) ports.apply(next);
  };
  const schedule = (clientX: number, clientY: number) => {
    const at = held();
    anchorX = clientX - at.left;
    anchorY = clientY - at.top;
    if (!frame) frame = requestAnimationFrame(flush);
  };

  const wheel = (event: WheelEvent) => {
    if (!event.ctrlKey && !(ports.meta && event.metaKey)) return;
    event.preventDefault();
    event.stopPropagation();
    // A pinch WebKit reports as a gesture is read from the gesture alone.
    if (pinchFrom > 0) return;
    factor *= wheelFactor(event.deltaY, event.deltaMode);
    schedule(event.clientX, event.clientY);
  };
  const gestureStart = (event: Event) => {
    event.preventDefault();
    pinchFrom = ports.view().zoom;
  };
  const gestureChange = (event: Event) => {
    const gesture = event as GestureEvent;
    if (!Number.isFinite(gesture.scale) || gesture.scale <= 0 || pinchFrom <= 0) return;
    event.preventDefault();
    target = pinchFrom * gesture.scale;
    schedule(gesture.clientX, gesture.clientY);
  };
  const gestureEnd = (event: Event) => {
    event.preventDefault();
    pinchFrom = 0;
  };

  element.addEventListener("wheel", wheel, { passive: false, capture: true });
  element.addEventListener("gesturestart", gestureStart, { passive: false });
  element.addEventListener("gesturechange", gestureChange, { passive: false });
  element.addEventListener("gestureend", gestureEnd, { passive: false });
  return () => {
    clearTimeout(idle);
    cancelAnimationFrame(frame);
    element.removeEventListener("wheel", wheel, { capture: true });
    element.removeEventListener("gesturestart", gestureStart);
    element.removeEventListener("gesturechange", gestureChange);
    element.removeEventListener("gestureend", gestureEnd);
  };
}
