import type { Viewport } from "./camera";
import type { Point } from "./lines";

export type ZoomRange = { min: number; max: number };

/** Round levels the keys step through, so a key after a pinch lands on one. */
const ZOOM_STEPS = [0.25, 0.33, 0.5, 0.67, 0.8, 1, 1.25, 1.5, 2] as const;

export const clampZoom = (zoom: number, range: ZoomRange) =>
  Number.isFinite(zoom) ? Math.min(range.max, Math.max(range.min, zoom)) : range.min;

/** The view at `zoom`, clamped, with the canvas point under `anchor` (canvas-relative screen) kept still. */
export function zoomAt(view: Viewport, zoom: number, anchor: Point, range: ZoomRange): Viewport {
  const next = clampZoom(zoom, range);
  if (Math.abs(next - view.zoom) < 1e-4) return view;
  const k = next / view.zoom;
  return {
    x: anchor.x - (anchor.x - view.x) * k,
    y: anchor.y - (anchor.y - view.y) * k,
    zoom: next,
  };
}

/** The next round level in or out from `zoom`, within the range. */
export function stepZoom(zoom: number, direction: 1 | -1, range: ZoomRange): number {
  const next =
    direction > 0
      ? ZOOM_STEPS.find((step) => step > zoom + 0.005)
      : ZOOM_STEPS.findLast((step) => step < zoom - 0.005);
  return clampZoom(next ?? (direction > 0 ? range.max : range.min), range);
}

/** Lines and pages of a wheel in pixels, and at most this many from one event. */
const LINE = 16;
const PAGE = 400;
const MOST = 25;

/**
 * The factor one wheel event zooms by: a pinch's small smooth deltas, or a
 * wheel's notch, bounded so one notch never jumps further than a step.
 */
export function wheelFactor(deltaY: number, deltaMode: number): number {
  const pixels = deltaMode === 1 ? deltaY * LINE : deltaMode === 2 ? deltaY * PAGE : deltaY;
  if (!Number.isFinite(pixels)) return 1;
  return 2 ** (-Math.max(-MOST, Math.min(MOST, pixels)) / 100);
}

const DEFAULT_KEYS: Record<string, 1 | -1 | 0> = { "=": 1, "+": 1, "-": -1, "0": 0 };

/**
 * Which way a key press zooms a canvas: by the command the keymap gives it,
 * or, where the keys name no command, by the default zoom keys.
 */
export function zoomKeyDirection(
  event: Pick<KeyboardEvent, "key" | "altKey" | "metaKey" | "ctrlKey">,
  command: string | null,
  mac: boolean,
): 1 | -1 | 0 | null {
  if (command === "zoom.in") return 1;
  if (command === "zoom.out") return -1;
  if (command === "zoom.reset") return 0;
  if (command !== null || event.altKey || !(mac ? event.metaKey : event.ctrlKey)) return null;
  return DEFAULT_KEYS[event.key] ?? null;
}
