import { SvelteSet } from "svelte/reactivity";
import { INKS, printSky, type Picture, type SkyFrame } from "./dither";
import type { Scene } from "./scenes";

let last: { key: string; pixels: ImageData } | null = null;
const shown = new SvelteSet<Scene>();

/** Whether this session has printed the scene already. */
export const seen = (scene: Scene) => shown.has(scene);
const keyOf = (scene: Scene, frame: SkyFrame) =>
  [
    scene,
    frame.columns,
    frame.rows,
    frame.dot,
    frame.density,
    frame.sky.x,
    frame.sky.y,
    frame.sky.w,
    frame.sky.h,
    frame.horizon,
    frame.quiet ? `${frame.quiet.x},${frame.quiet.y},${frame.quiet.rx},${frame.quiet.ry}` : "",
  ].join(" ");

/** Lets the last print go, for a page that will not show the sky again soon. */
export function releasePrint() {
  last = null;
}

/** The printed sky for a frame. The last one is kept, so the next new tab of
 *  the same size shows it without printing again. */
export function printed(scene: Scene, picture: Picture, frame: SkyFrame): ImageData {
  const key = keyOf(scene, frame);
  if (last?.key === key) return last.pixels;
  const pixels = new ImageData(frame.columns, frame.rows);
  printSky(pixels.data, picture, INKS[scene], frame);
  last = { key, pixels };
  shown.add(scene);
  return pixels;
}
