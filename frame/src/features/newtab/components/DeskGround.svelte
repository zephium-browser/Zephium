<script lang="ts">
  import {
    ALPHA_STEPS,
    MAX_DOTS,
    groundScale,
    writeGroundDots,
    type Ground,
    type GroundRect,
    type GroundFocus,
  } from "../lib/dots";
  import type { Viewport } from "$shared/canvas";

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
    camera?: Viewport | null;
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

  const dots = new Float32Array(MAX_DOTS * 3);
  const light = { x: 0, y: 0, rx: 0, ry: 0 };
  const ground: Ground = { width: 0, height: 0, focus: light };
  const ink = $derived.by(() => {
    void theme;
    return canvas ? getComputedStyle(canvas).color : "";
  });

  $effect(() => {
    const element = canvas;
    return () => {
      if (element) element.width = element.height = 0;
    };
  });

  // Drawn when the ground, the camera or the theme changes: never while all three are still.
  $effect(() => {
    const element = canvas;
    const w = width;
    const h = height;
    if (!element) return;
    const scale = groundScale(w, h, window.devicePixelRatio);
    if (!scale) {
      if (element.width || element.height) element.width = element.height = 0;
      return;
    }
    ground.width = w;
    ground.height = h;
    ground.view = camera;
    ground.clear = clear;
    light.x = focus.x * w;
    light.y = focus.y * h;
    light.rx = focus.rx * w;
    light.ry = focus.ry * h;
    const used = writeGroundDots(ground, dots);
    const pixelsWide = Math.max(1, Math.floor(w * scale));
    const pixelsHigh = Math.max(1, Math.floor(h * scale));
    // Shrink first when rotating a wide surface into a tall one.
    if (pixelsHigh < element.height) element.height = pixelsHigh;
    if (element.width !== pixelsWide) element.width = pixelsWide;
    if (element.height !== pixelsHigh) element.height = pixelsHigh;
    const context = element.getContext("2d");
    if (!context) return;
    context.setTransform(pixelsWide / w, 0, 0, pixelsHigh / h, 0, 0);
    context.clearRect(0, 0, w, h);
    context.fillStyle = ink;
    // A grain keeps nearly its size as the desk zooms, so it reads as the desk's surface.
    const zoomed = Math.min(1.15, Math.max(0.75, Math.sqrt(camera?.zoom ?? 1)));
    for (let step = 1; step <= ALPHA_STEPS; step++) {
      const share = step / ALPHA_STEPS;
      // One size everywhere: only how much of a dot shows changes.
      const radius = 0.8 * zoomed;
      context.globalAlpha = share;
      context.beginPath();
      for (let index = 0; index < used; index += 3) {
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

<!-- The desk's grain: dots on the window's material, and nothing else. -->
<div class="ground" aria-hidden="true" bind:clientWidth={width} bind:clientHeight={height}>
  <canvas bind:this={canvas}></canvas>
</div>

<style>
  .ground {
    position: absolute;
    inset: 0;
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
