<script lang="ts">
  import { getContext, untrack } from "svelte";
  import { homeTop, type HomeTop } from "../../lib/context";
  import type { Line } from "../../lib/fan";
  import type { HomeNode } from "../../lib/layout";

  let { data }: { data: { item: Extract<HomeNode, { kind: "lines" }> } } = $props();
  const top = getContext<HomeTop>(homeTop);
  let item = $derived(data.item);
  const key = (line: Line) => line.to ?? `trunk:${line.from}`;
  // A line draws itself once, as what it leads to arrives; a trunk, when all it leads to does.
  // One drawn before is simply there.
  let growing = $derived.by(() => {
    const lines = item.lines;
    return untrack(() => {
      const kids = (from: string) => lines.filter((one) => one.from === from && one.to !== null);
      return new Set(
        lines
          .filter((line) =>
            line.to === null
              ? kids(line.from).every((kid) => top.arrived(kid.to!))
              : top.arrived(line.to),
          )
          .map(key),
      );
    });
  });
  let lit = $derived(item.lines.filter((line) => line.to !== null && top.lit(line.to)));
</script>

<svg
  class="lines"
  aria-hidden="true"
  width={item.box.width}
  height={item.box.height}
  viewBox={`0 0 ${item.box.width} ${item.box.height}`}
>
  {#each item.lines as line (key(line))}
    <path
      d={line.d}
      class={line.state}
      class:grow={line.state === "drawn" && growing.has(key(line))}
      pathLength={line.state === "drawn" ? 1 : undefined}
    />
  {/each}
  {#each lit as line (line.to)}
    <path d={line.full ?? line.d} class="lit" />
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
    stroke: var(--home-line);
    stroke-width: 1.25;
    stroke-linecap: round;
    transition: stroke var(--motion-fast) var(--ease-out);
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
