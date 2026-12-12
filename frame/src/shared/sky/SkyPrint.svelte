<script lang="ts">
  import { frameFor, type Quiet, type SkyFrame } from "./dither";
  import type { Box } from "./place";
  import { loadPicture } from "./picture";
  import { frostFrom, printed } from "./print.svelte";
  import type { Scene } from "./scenes";

  let {
    scene,
    width,
    height,
    sky,
    horizon,
    pictureHorizon,
    zoom = 1,
    quiet = null,
    onready,
  }: {
    scene: Scene;
    /** The page's size, in page pixels. */
    width: number;
    height: number;
    /** Where the picture lies on the page (placeSky). */
    sky: Box;
    /** The page's horizon, in page pixels. */
    horizon: number;
    pictureHorizon: number;
    /** How much larger than its own size the page is ever drawn: a page a
     *  camera closes in on is printed for its closest view. */
    zoom?: number;
    /** Where the page's type stands, so the sky is held quieter behind it. */
    quiet?: Quiet | null;
    /** The scene is painted or the page can show its fallback colour. */
    onready?: (scene: Scene) => void;
  } = $props();

  let density = $state(globalThis.devicePixelRatio || 1);
  // Moving the window to a screen of another density reprints it there.
  $effect(() => {
    const query = matchMedia(`(resolution: ${density}dppx)`);
    const moved = () => (density = globalThis.devicePixelRatio || 1);
    query.addEventListener("change", moved, { once: true });
    return () => query.removeEventListener("change", moved);
  });

  let canvas = $state<HTMLCanvasElement>();
  let scale = $derived(density * zoom);
  let size = $derived(frameFor(width, height, scale));
  let frame = $derived<SkyFrame>({ ...size, density: scale, sky, horizon, pictureHorizon, quiet });

  // Printed as soon as its picture is read, once per change the page settles:
  // a resize prints each size it is laid out at, and nothing runs at rest. No
  // animation frame is waited for, so a window still hidden is printed before
  // it is shown.
  $effect(() => {
    const wanted = frame;
    const target = canvas;
    const wantedScene = scene;
    if (!target || wanted.columns <= 0 || wanted.rows <= 0 || wanted.sky.w <= 0) return;
    let live = true;
    const draw = async () => {
      let painted = false;
      try {
        const picture = await loadPicture(wantedScene);
        if (!live) return;
        if (target.width !== wanted.columns) target.width = wanted.columns;
        if (target.height !== wanted.rows) target.height = wanted.rows;
        const context = target.getContext("2d");
        if (!context) return;
        context.putImageData(printed(wantedScene, picture, wanted), 0, 0);
        painted = true;
        frostFrom(wantedScene, target);
      } catch {
        // The page can use its own colour. If only the frost failed, keep the print.
      } finally {
        if (live) {
          // A theme change can reuse the same canvas at the same size.
          if (!painted) target.width = 0;
          onready?.(wantedScene);
        }
      }
    };
    void draw();
    return () => {
      live = false;
    };
  });
</script>

<!-- One dot of the print is a whole number of device pixels, so the screen
     stays crisp at any size: the canvas is the dots, scaled up without
     smoothing. -->
<canvas
  bind:this={canvas}
  class="sky-print"
  aria-hidden="true"
  style:width={`${(size.columns * size.dot) / scale}px`}
  style:height={`${(size.rows * size.dot) / scale}px`}
></canvas>

<style>
  .sky-print {
    position: absolute;
    inset-block-start: 0;
    inset-inline-start: 0;
    image-rendering: pixelated;
    pointer-events: none;
  }
</style>
