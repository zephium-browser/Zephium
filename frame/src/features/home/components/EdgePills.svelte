<script lang="ts">
  import {
    ArrowDown01Icon,
    ArrowLeft01Icon,
    ArrowRight01Icon,
    ArrowUp01Icon,
  } from "@hugeicons/core-free-icons";
  import type { CanvasSearchGroup, Viewport } from "$shared/canvas";
  import Chip from "$shared/ui/Chip";
  import Icon from "$shared/ui/Icon";
  import * as m from "$shared/i18n/messages";
  import { outside, type Side } from "../lib/edges";

  /** One pill on each edge past which something on the desk stands, counting what is there. */
  let {
    groups,
    camera,
    top,
    bottom,
    onreveal,
  }: {
    groups: readonly CanvasSearchGroup[];
    camera: Viewport | null;
    top: number;
    bottom: number;
    onreveal: (group: string) => void;
  } = $props();
  let width = $state(0);
  let height = $state(0);
  let sides = $derived(
    camera && width && height
      ? outside(groups, camera, { width, height, top, bottom })
      : new Map<Side, { count: number; nearest: string }>(),
  );
  const ICON = {
    left: ArrowLeft01Icon,
    right: ArrowRight01Icon,
    top: ArrowUp01Icon,
    bottom: ArrowDown01Icon,
  };
  const WORDS = {
    left: m.spine_edge_earlier,
    right: m.spine_edge_later,
    top: m.spine_edge_above,
    bottom: m.spine_edge_below,
  };
</script>

<div
  class="pills"
  bind:clientWidth={width}
  bind:clientHeight={height}
  style:--top={`${top}px`}
  style:--bottom={`${bottom}px`}
>
  {#each [...sides] as [side, { count, nearest }] (side)}
    <span class="pill" data-side={side}>
      <Chip label={WORDS[side]({ count })} size="compact" onclick={() => onreveal(nearest)}>
        {#snippet leading()}<Icon icon={ICON[side]} size={12} />{/snippet}
      </Chip>
    </span>
  {/each}
</div>

<style>
  .pills {
    position: absolute;
    inset: 0;
    pointer-events: none;
  }

  .pill {
    position: absolute;
    pointer-events: auto;
    animation: show var(--motion-base) var(--ease-out) both;
  }

  .pill[data-side="left"] {
    inset-block-start: 50%;
    left: 16px;
    translate: 0 -50%;
  }

  .pill[data-side="right"] {
    inset-block-start: 50%;
    right: 16px;
    translate: 0 -50%;
  }

  .pill[data-side="top"] {
    inset-block-start: calc(var(--top) + 12px);
    left: 50%;
    translate: -50% 0;
  }

  .pill[data-side="bottom"] {
    inset-block-end: calc(var(--bottom) + 12px);
    left: 50%;
    translate: -50% 0;
  }

  @keyframes show {
    from {
      opacity: 0;
    }
  }

  @media (prefers-reduced-motion: reduce) {
    .pill {
      animation: none;
    }
  }
</style>
