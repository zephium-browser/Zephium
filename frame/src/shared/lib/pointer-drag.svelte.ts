/** A pointer drag gesture, modelled on the tab column's.
 *
 *  Not an HTML5 drag: that API cannot style what it carries, fires no move
 *  events over its own source, and behaves differently on every platform. This
 *  is the same pointer-capture gesture the sidebar already uses — a movement
 *  threshold so a click stays a click, capture so the pointer cannot escape the
 *  element, and a frame-throttled position so a drag costs one layout a frame.
 */
export type DragPosition = { x: number; y: number };

/** Pixels of movement before a press becomes a drag rather than a click. */
const THRESHOLD = 4;

export function createPointerDrag<T>(options: {
  /** A change of profile, folder or list cancels the gesture. */
  scope: () => unknown;
  /** Where the pointer let go. `target` is whatever sits under it. */
  ondrop: (item: T, target: Element | null, at: DragPosition) => void;
  threshold?: number;
}) {
  const threshold = options.threshold ?? THRESHOLD;

  let carrying = $state<T | null>(null);
  let at = $state<DragPosition>({ x: 0, y: 0 });
  let press: {
    pointerId: number;
    source: HTMLElement;
    origin: DragPosition;
    item: T;
    listeners: AbortController;
  } | null = null;
  let queued: DragPosition = { x: 0, y: 0 };
  let frame = 0;
  // Capture can be lost before the release click, or the click may never come.
  let dragged: number | null = null;

  function reset() {
    if (!press) return;
    const { pointerId, source, listeners } = press;
    press = null;
    listeners.abort();
    if (frame !== 0) {
      cancelAnimationFrame(frame);
      frame = 0;
    }
    carrying = null;
    if (source.hasPointerCapture(pointerId)) source.releasePointerCapture(pointerId);
  }

  function cancel(event: PointerEvent) {
    if (event.pointerId === press?.pointerId) reset();
  }

  $effect(() => {
    options.scope();
    return reset;
  });

  return {
    /** The item being carried, or null while nothing is. */
    get item() {
      return carrying;
    },
    get at() {
      return at;
    },
    /** Ignore the release click, never a keyboard activation or a different pointer. */
    absorbClick(event?: MouseEvent) {
      if (dragged === null || !event?.detail || event.button !== 0) return false;
      if (event instanceof PointerEvent && event.pointerId !== dragged) return false;
      dragged = null;
      return true;
    },
    begin(event: PointerEvent, item: T | null) {
      const source = event.currentTarget;
      if (event.button !== 0 || !(source instanceof HTMLElement)) return;
      if (press && event.pointerId !== press.pointerId) return;
      reset();
      dragged = null;
      if (item === null) return;
      const listeners = new AbortController();
      const { signal } = listeners;
      const origin = { x: event.clientX, y: event.clientY };
      press = { pointerId: event.pointerId, source, origin, item, listeners };
      // Before capture a quick release may land outside the row. The row
      // handles a real drop before the event bubbles up to the window.
      window.addEventListener("pointerup", cancel, { signal });
      window.addEventListener("pointercancel", cancel, { signal });
      window.addEventListener("blur", reset, { signal });
      source.addEventListener(
        "lostpointercapture",
        (lost) => {
          if (lost.target === source) cancel(lost);
        },
        { signal },
      );
    },
    move(event: PointerEvent) {
      if (!press || event.pointerId !== press.pointerId) return;
      const { source, origin, item } = press;
      if (!source.isConnected || (event.pointerType === "mouse" && !(event.buttons & 1))) {
        reset();
        return;
      }
      if (carrying === null) {
        if (Math.abs(event.clientX - origin.x) + Math.abs(event.clientY - origin.y) <= threshold)
          return;
        try {
          source.setPointerCapture(event.pointerId);
        } catch {
          // The pointer can be gone by the time the move reaches its row.
          reset();
          return;
        }
        carrying = item;
        dragged = event.pointerId;
      }
      queued = { x: event.clientX, y: event.clientY };
      if (frame !== 0) return;
      frame = requestAnimationFrame(() => {
        frame = 0;
        at = queued;
      });
    },
    end(event: PointerEvent) {
      if (!press || event.pointerId !== press.pointerId) return;
      const item = press.source.isConnected ? carrying : null;
      reset();
      if (item === null) return;
      // Read the drop target before anything re-renders under the pointer.
      options.ondrop(item, document.elementFromPoint(event.clientX, event.clientY), {
        x: event.clientX,
        y: event.clientY,
      });
    },
    cancel,
  };
}
