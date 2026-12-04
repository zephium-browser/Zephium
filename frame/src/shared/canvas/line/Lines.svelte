<script lang="ts" module>
  import type { Point } from "../lines";
  import type { LineTone } from "./Line.svelte";

  export type DrawnLine = {
    id: string;
    points: readonly Point[];
    tone?: LineTone;
    arrow?: boolean;
    label?: string;
    draw?: boolean;
  };
</script>

<script lang="ts">
  import Line from "./Line.svelte";

  let {
    lines,
    width = 1,
    height = 1,
  }: {
    lines: readonly DrawnLine[];
    /** The box the lines are drawn in; they may run past it. */
    width?: number;
    height?: number;
  } = $props();
</script>

<!-- Lines over whatever holds them, in its own coordinates: never a target, never in the way. -->
<svg class="canvas-lines" aria-hidden="true" {width} {height} viewBox={`0 0 ${width} ${height}`}>
  {#each lines as line (line.id)}<Line
      points={line.points}
      tone={line.tone}
      arrow={line.arrow}
      label={line.label}
      draw={line.draw}
    />{/each}
</svg>

<style>
  .canvas-lines {
    position: absolute;
    inset-block-start: 0;
    inset-inline-start: 0;
    display: block;
    overflow: visible;
    pointer-events: none;
  }
</style>
