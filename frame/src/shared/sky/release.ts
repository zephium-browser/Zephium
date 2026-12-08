import { releasePicture } from "./picture";
import { releasePrint } from "./print.svelte";

let surfaces = 0;

/** On the last sky's departure its decoded source and cached print can go too. */
export function skySurface(canvas: HTMLCanvasElement) {
  surfaces++;
  return () => {
    canvas.width = 0;
    canvas.height = 0;
    if (--surfaces === 0) {
      releasePicture();
      releasePrint();
    }
  };
}
