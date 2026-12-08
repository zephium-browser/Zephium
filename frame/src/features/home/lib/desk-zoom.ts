import { isComposing } from "$shared/lib/keyboard";
import { stepZoom, zoomAt, zoomGestures, zoomKeyDirection, type Viewport } from "$shared/canvas";
import { keymap } from "$domain/keymap";
import { acceleratorFrom } from "$shared/lib/accelerator";
import { IS_MAC } from "$shared/platform";

export type DeskZoomPorts = {
  view: () => Viewport;
  /** Where a glide already under way is headed, so a held key keeps stepping. */
  aim: () => Viewport | null;
  range: { min: number; max: number };
  /** The visible room: the key zoom holds its middle still. */
  room: () => { width: number; height: number; top: number; bottom: number };
  started: () => void;
  apply: (next: Viewport) => void;
  glide: (next: Viewport) => void;
};

/**
 * The desk's zoom: Ctrl (⌘ on macOS) and the wheel or a pinch at the pointer,
 * the zoom keys at the room's middle. Loaded once the desk is drawn.
 */
export function deskZoom(element: HTMLElement, ports: DeskZoomPorts): () => void {
  const stop = zoomGestures(element, {
    view: ports.view,
    range: ports.range,
    meta: IS_MAC,
    started: ports.started,
    apply: ports.apply,
  });
  const keys = (event: KeyboardEvent) => {
    if (event.defaultPrevented || isComposing(event) || !(event.metaKey || event.ctrlKey)) return;
    const room = ports.room();
    if (!element.isConnected || !(element.checkVisibility?.() ?? true) || room.width <= 0) return;
    const active = document.activeElement;
    if (active instanceof Element && !element.contains(active) && active.closest('[role="dialog"]'))
      return;
    const pressed = acceleratorFrom(event, IS_MAC);
    const command = pressed === null ? null : keymap.commandFor(event, IS_MAC, pressed);
    const direction = zoomKeyDirection(event, command, IS_MAC);
    if (direction === null) return;
    event.preventDefault();
    const from = ports.aim() ?? ports.view();
    const zoom = direction === 0 ? 1 : stepZoom(from.zoom, direction, ports.range);
    const middle = { x: room.width / 2, y: (room.top + room.height - room.bottom) / 2 };
    ports.started();
    ports.glide(zoomAt(from, zoom, middle, ports.range));
  };
  window.addEventListener("keydown", keys, { capture: true });
  return () => {
    stop();
    window.removeEventListener("keydown", keys, { capture: true });
  };
}
