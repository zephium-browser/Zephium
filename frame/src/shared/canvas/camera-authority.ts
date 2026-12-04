import { validRevision } from "$shared/ipc/work-identity";
import type { Viewport } from "./camera";
import type { Point } from "./lines";
import { zoomAt, type ZoomRange } from "./zoom";

const QUIET_MS = 240;
export type CameraGesture = "pan" | "drag" | "pinch" | "resize" | "marquee";

/**
 * The one authority over a canvas's camera. The person's moves are local
 * until they have been quiet a moment; native views only land when newer and
 * nothing local is under way. Once the person picks a zoom, it is theirs:
 * every move the canvas makes by itself goes through `keep`, which pans to
 * what it wanted to show at that zoom instead of zooming.
 */
export function cameraAuthority(
  initial: string | undefined,
  settled: () => void,
  range: ZoomRange = { min: 0.2, max: 2 },
) {
  let revision = validRevision(initial) ? BigInt(initial) : 0n;
  let local = false;
  let disposed = false;
  let chosen: number | null = null;
  const held = new Set<CameraGesture>();
  let deadline = 0;
  let timer: ReturnType<typeof setTimeout> | undefined;

  function finish() {
    timer = undefined;
    if (held.size) return;
    const left = deadline - performance.now();
    if (left > 0) timer = setTimeout(finish, left);
    else {
      local = false;
      settled();
    }
  }

  function moved() {
    if (disposed) return;
    local = true;
    deadline = performance.now() + QUIET_MS;
    if (!held.size && timer === undefined) timer = setTimeout(finish, QUIET_MS);
  }

  function newer(next: string | undefined) {
    if (!validRevision(next) || BigInt(next) <= revision) return false;
    revision = BigInt(next);
    return true;
  }

  return {
    get disposed() {
      return disposed;
    },
    get local() {
      return local;
    },
    /** The zoom the person picked, or null while the canvas still frames by itself. */
    get chosen() {
      return chosen;
    },
    moved,
    take(basis: string | undefined) {
      newer(basis);
      moved();
    },
    hold(gesture: CameraGesture) {
      held.add(gesture);
      moved();
    },
    release(gesture: CameraGesture) {
      if (!held.delete(gesture)) return;
      moved();
    },
    /** The person set this zoom: a pinch, the zoom keys, Fit, actual size. */
    choose(zoom: number) {
      if (Number.isFinite(zoom) && zoom > 0) chosen = zoom;
    },
    /**
     * A move the canvas makes by itself, at the person's zoom once they have
     * one: `anchor` (canvas-relative screen) is the point of `view` that
     * should stand where `view` puts it, usually the start of what it shows.
     */
    keep(view: Viewport, anchor: Point): Viewport {
      if (chosen === null || Math.abs(view.zoom - chosen) < 1e-4) return view;
      return zoomAt(view, chosen, anchor, range);
    },
    admit(next: string) {
      return !disposed && newer(next) && !local;
    },
    blur() {
      if (held.size) {
        held.clear();
        moved();
      }
    },
    destroy() {
      disposed = true;
      clearTimeout(timer);
    },
  };
}
