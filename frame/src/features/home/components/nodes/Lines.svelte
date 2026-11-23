<script lang="ts">
  import { getContext, untrack } from "svelte";
  import { homeTop, type HomeTop } from "../../lib/context";
  import type { HomeNode } from "../../lib/layout";

  let { data }: { data: { item: Extract<HomeNode, { kind: "lines" }> } } = $props();
  const top = getContext<HomeTop>(homeTop);
  let item = $derived(data.item);
  // A line draws itself once, as the child arrives.
  let growing = $derived.by(() => {
    const lines = item.lines;
    return untrack(
      () => new Set(lines.filter((line) => top.arrived(line.to)).map((line) => line.to)),
    );
  });
  let lit = $derived(item.lines.filter((line) => top.lit(line.to)));
</script>

<svg
  class="lines"
  aria-hidden="true"
  width={item.box.width}
  height={item.box.height}
  viewBox={`0 0 ${item.box.width} ${item.box.height}`}
>
  <!-- Routes of one parent run over each other: drawn solid and dimmed together, they are one cable. -->
  <g class="cable">
    {#each item.lines as line (line.to)}
      <path
        d={line.d}
        class={line.state}
        class:grow={line.state === "drawn" && growing.has(line.to)}
        pathLength={line.state === "drawn" ? 1 : undefined}
      />
    {/each}
  </g>
  {#each lit as line (line.to)}
    <path d={line.d} class="lit" />
  {/each}
</svg>

<style>
  .lines {
    display: block;
    overflow: visible;
    pointer-events: none;
  }

  path {
    fill: none;
    stroke: var(--color-text);
    stroke-width: 1.25;
    stroke-linecap: round;
    stroke-linejoin: round;
  }

  .cable {
    opacity: var(--home-line-strength);
  }

  .lit {
    stroke: var(--home-line-lit);
    stroke-width: 1.5;
  }

  /* A line to a node still being read, or one that could not be: quieter, never moving. */
  .reading {
    stroke-dasharray: 2 5;
  }

  .refused {
    stroke-dasharray: 1 5;
    opacity: 0.7;
  }

  .grow {
    stroke-dasharray: 1;
    animation: grow var(--motion-page) var(--ease-out) backwards;
  }

  @keyframes grow {
    from {
      stroke-dashoffset: 1;
    }

    to {
      stroke-dashoffset: 0;
    }
  }

  @media (prefers-reduced-motion: reduce) {
    .grow {
      animation: none;
    }
  }

  :global(:root[data-reduce-motion="true"]) .grow {
    animation: none;
  }
</style>
