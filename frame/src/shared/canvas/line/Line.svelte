<script lang="ts" module>
  /** How much a line says: at rest, picked out or lit, or carrying work now. */
  export type LineTone = "quiet" | "strong" | "live";
</script>

<script lang="ts">
  import { onMount } from "svelte";
  import { duration, easing, reducedMotion } from "$shared/lib/motion";
  import { arrowPath, labelSpot, roundedPath, type Point } from "../lines";

  let {
    points,
    tone = "quiet",
    arrow = false,
    label,
    draw = false,
  }: {
    /** The route, straight segments with square turns: `connect`, `branch`, `merge` or `tieRoute`. */
    points: readonly Point[];
    tone?: LineTone;
    /** An open arrowhead where the line ends. */
    arrow?: boolean;
    /** A few words beside the line's longest stretch. */
    label?: string;
    /** The line draws itself in from its start, once, as it first appears. */
    draw?: boolean;
  } = $props();
  const path = $derived(roundedPath(points));
  const head = $derived(arrow ? arrowPath(points) : "");
  const spot = $derived(label ? labelSpot(points) : null);
  let line = $state<SVGPathElement>();
  onMount(() => {
    if (!draw || !line) return;
    if (reducedMotion()) {
      line.animate([{ opacity: 0 }, { opacity: 1 }], {
        duration: duration("fast"),
        easing: easing("out"),
      });
      return;
    }
    line.animate([{ strokeDashoffset: 1 }, { strokeDashoffset: 0 }], {
      duration: duration("page"),
      easing: easing("emphasized"),
    });
  });
</script>

<!-- An SVG fragment: draw it inside an <svg>, or many at once with Lines. -->
<g class="canvas-line" data-tone={tone}>
  <path
    bind:this={line}
    d={path}
    pathLength={draw ? 1 : undefined}
    stroke-dasharray={draw ? 1 : undefined}
  />
  {#if head}<path class="head" d={head} />{/if}
  {#if spot && label}<text
      x={spot.along === "x" ? spot.x : spot.x + 8}
      y={spot.along === "x" ? spot.y - 6 : spot.y}
      text-anchor={spot.along === "x" ? "middle" : "start"}
      dominant-baseline={spot.along === "x" ? "auto" : "middle"}>{label}</text
    >{/if}
</g>

<style>
  .canvas-line {
    --line: var(--canvas-line);

    pointer-events: none;
  }

  .canvas-line[data-tone="strong"],
  .canvas-line[data-tone="live"] {
    --line: var(--canvas-line-strong);
  }

  path {
    fill: none;
    stroke: var(--line);
    stroke-width: var(--canvas-line-width);
    stroke-linecap: round;
    stroke-linejoin: round;
    vector-effect: non-scaling-stroke;
    transition: stroke var(--motion-base) var(--ease-out);
  }

  text {
    fill: var(--color-muted);
    font-size: var(--text-caption);
    font-family: inherit;
  }

  @media (forced-colors: active) {
    path {
      stroke: CanvasText;
    }

    text {
      fill: CanvasText;
    }
  }
</style>
