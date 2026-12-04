import { releasePicture } from "./picture";
import { releasePrint } from "./print.svelte";

/** Lets the sky's decoded picture and last print go once nothing will show it soon. */
export function releaseSky() {
  releasePicture();
  releasePrint();
}
