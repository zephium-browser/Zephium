<script lang="ts">
  import { ALPHA_STEPS, groundDots, type GroundRect, type GroundFocus } from "../lib/dots";
  import type { DeskCamera } from "../lib/desk";

  let {
    focus,
    clear = null,
    camera = null,
  }: {
    /** Where the work is before anything is drawn, as fractions of the ground. */
    focus: GroundFocus;
    /** What stands on the ground, in its pixels: the dots open round each. */
    clear?: readonly GroundRect[] | null;
    /** The canvas's camera, once there is one: the dots are the desk's and move with it. */
    camera?: DeskCamera | null;
  } = $props();

  let canvas = $state<HTMLCanvasElement>();
  let width = $state(0);
  let height = $state(0);
  // A change of theme repaints with the new ink.
  let theme = $state(document.documentElement.dataset.theme ?? "");
  $effect(() => {
    const root = document.documentElement;
    const watch = new MutationObserver(() => (theme = root.dataset.theme ?? ""));
    watch.observe(root, { attributes: true, attributeFilter: ["data-theme"] });
    return () => watch.disconnect();
  });

  // The breath of light stands over the work on screen, kept off the edges.
  let light = $derived.by(() => {
    const work = camera?.work;
    if (!camera || !work || width <= 0 || height <= 0) return { x: focus.x, y: focus.y };
    const { view } = camera;
    const clamp = (value: number) => Math.min(0.8, Math.max(0.2, value));
    return {
      x: clamp(((work.x + work.width / 2) * view.zoom + view.x) / width),
      y: clamp(((work.y + work.height / 2) * view.zoom + view.y) / height),
    };
  });

  // Drawn when the ground, the camera or the theme changes: never while all three are still.
  $effect(() => {
    void theme;
    const element = canvas;
    const w = width;
    const h = height;
    if (!element || w <= 0 || h <= 0) return;
    const dots = groundDots({
      width: w,
      height: h,
      view: camera?.view,
      focus: { x: focus.x * w, y: focus.y * h, rx: focus.rx * w, ry: focus.ry * h },
      clear,
    });
    const scale = Math.min(2, window.devicePixelRatio || 1);
    const pixelsWide = Math.round(w * scale);
    const pixelsHigh = Math.round(h * scale);
    if (element.width !== pixelsWide || element.height !== pixelsHigh) {
      element.width = pixelsWide;
      element.height = pixelsHigh;
    }
    const context = element.getContext("2d");
    if (!context) return;
    context.setTransform(scale, 0, 0, scale, 0, 0);
    context.clearRect(0, 0, w, h);
    context.fillStyle = getComputedStyle(element).color;
    // A grain keeps nearly its size as the desk zooms, so it reads as the desk's surface.
    const zoomed = Math.min(1.15, Math.max(0.75, Math.sqrt(camera?.view.zoom ?? 1)));
    for (let step = 1; step <= ALPHA_STEPS; step++) {
      const share = step / ALPHA_STEPS;
      // A halftone: a dot grows as well as brightens toward the work.
      const radius = (0.55 + 0.6 * share) * zoomed;
      context.globalAlpha = 0.25 + 0.75 * share;
      context.beginPath();
      for (let index = 0; index < dots.length; index += 3) {
        if (dots[index + 2] !== step) continue;
        const x = dots[index]!;
        const y = dots[index + 1]!;
        context.moveTo(x + radius, y);
        context.arc(x, y, radius, 0, Math.PI * 2);
      }
      context.fill();
    }
  });
</script>

<!-- The window's material, lit faintly where the work is, with its grain of dots. -->
<div
  class="ground"
  aria-hidden="true"
  bind:clientWidth={width}
  bind:clientHeight={height}
  style:--focus-x={`${light.x * 100}%`}
  style:--focus-y={`${light.y * 100}%`}
>
  <canvas bind:this={canvas}></canvas>
</div>

<style>
  .ground {
    position: absolute;
    inset: 0;

    /* Closest-side, so the light is gone before any edge: the ground never
       steps where it meets the left side or the window's foot. */
    background: radial-gradient(
      closest-side at var(--focus-x) var(--focus-y),
      var(--ground-light),
      transparent
    );
    pointer-events: none;
  }

  canvas {
    position: absolute;
    inset: 0;
    inline-size: 100%;
    block-size: 100%;
    color: var(--ground-dot);
  }

  @media (forced-colors: active) {
    .ground {
      display: none;
    }
  }
</style>
