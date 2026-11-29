<script lang="ts">
  import type { MapLaid } from "../../lib/map/layout";

  let { laid, reading }: { laid: MapLaid; reading: boolean } = $props();
</script>

<svg
  class="lines"
  aria-hidden="true"
  width={laid.width}
  height={laid.height}
  viewBox={`0 0 ${laid.width} ${laid.height}`}
>
  <g class="cable">
    {#each laid.paths as path (path.id)}<path d={path.d} />{/each}
    {#if laid.stub}<path
        class="stub"
        class:reading
        d={`M${laid.stub.x} ${laid.stub.y}H${laid.stub.x + laid.stub.width}`}
        pathLength="1"
      />{/if}
  </g>
</svg>

<style>
  .lines {
    position: absolute;
    inset: 0;
    display: block;
    overflow: visible;
    pointer-events: none;
  }

  .cable {
    opacity: var(--home-line-strength);
  }

  path {
    fill: none;
    stroke: var(--color-text);
    stroke-width: 1.5;
    stroke-linecap: round;
    stroke-linejoin: round;
  }

  .stub.reading {
    stroke-dasharray: 1;
    animation: draw 600ms var(--ease-out) backwards;
  }

  @keyframes draw {
    from {
      stroke-dashoffset: 1;
    }

    to {
      stroke-dashoffset: 0;
    }
  }

  @media (prefers-reduced-motion: reduce) {
    .stub.reading {
      animation: none;
    }
  }

  :global(:root[data-reduce-motion="true"]) .stub.reading {
    animation: none;
  }
</style>
