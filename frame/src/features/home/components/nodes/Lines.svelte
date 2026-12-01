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
  let bands = $derived(item.lines.flatMap((line) => (line.band ? [line.band] : [])));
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
    {#each item.lines as line (`${line.from}>${line.to}`)}
      <path
        d={line.d}
        class={line.state}
        class:grow={line.state === "drawn" && growing.has(line.to)}
        pathLength={line.state === "drawn" ? 1 : undefined}
      />
    {/each}
  </g>
  {#each lit as line (`${line.from}>${line.to}`)}
    <path d={line.d} class="lit" />
  {/each}
  <!-- To the page the agent is on now, the shimmer's band of light travels the cable. -->
  {#each bands as band, n (n)}
    <path d={band.d} class="band" data-phase={band.phase} pathLength="1" />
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
  .reading,
  .live {
    stroke-dasharray: 2 5;
  }

  /* The shimmer's band and timing, along the cable: in to the part, on to
     the page, a rest, and again. Behind the pictures it shows in their gaps. */
  .band {
    stroke: var(--shimmer-lit, var(--color-text));
    stroke-width: 1.5;
    stroke-dasharray: 0.3 1.7;
    stroke-dashoffset: 0.3;
    opacity: 0.85;
    animation: 2.4s linear infinite;
  }

  .band[data-phase="in"] {
    animation-name: band-in;
  }

  .band[data-phase="on"] {
    stroke-dasharray: 0.5 1.5;
    stroke-dashoffset: 0.5;
    animation-name: band-on;
  }

  @keyframes band-in {
    0% {
      stroke-dashoffset: 0.3;
    }

    50%,
    100% {
      stroke-dashoffset: -1;
    }
  }

  @keyframes band-on {
    0%,
    44% {
      stroke-dashoffset: 0.5;
    }

    72%,
    100% {
      stroke-dashoffset: -1;
    }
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

  /* Without motion the line into the live page is simply lit, whole and still. */
  @media (prefers-reduced-motion: reduce) {
    .grow {
      animation: none;
    }

    .band[data-phase] {
      animation: none;
      stroke-dasharray: none;
    }
  }

  :global(:root[data-reduce-motion="true"]) .grow {
    animation: none;
  }

  :global(:root[data-reduce-motion="true"]) .band[data-phase] {
    animation: none;
    stroke-dasharray: none;
  }
</style>
