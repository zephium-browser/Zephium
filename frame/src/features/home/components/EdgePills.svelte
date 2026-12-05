<script lang="ts">
  import {
    ArrowDown01Icon,
    ArrowLeft01Icon,
    ArrowRight01Icon,
    ArrowUp01Icon,
  } from "@hugeicons/core-free-icons";
  import type { CanvasSearchGroup, Rect, Viewport } from "$shared/canvas";
  import Chip from "$shared/ui/Chip";
  import Icon from "$shared/ui/Icon";
  import * as m from "$shared/i18n/messages";
  import { onScreen, outside, pillSpot, PILL } from "../lib/edges";

  /**
   * One pill on each edge past which something on the desk stands, counting
   * what is there, in a clear gutter at that edge; never over anything drawn.
   * `camera` is where the desk rests: while it moves the pills step aside and
   * stand again once it rests.
   */
  let {
    groups,
    avoid = [],
    camera,
    moving = false,
    top,
    bottom,
    onreveal,
  }: {
    groups: readonly CanvasSearchGroup[];
    /** Whatever else is drawn on the desk, its cards and runs, in canvas space. */
    avoid?: readonly Rect[];
    camera: Viewport | null;
    moving?: boolean;
    top: number;
    bottom: number;
    onreveal: (group: string) => void;
  } = $props();
  let width = $state(0);
  let height = $state(0);
  const drawn = (group: CanvasSearchGroup) => group.map?.content ?? group.box;
  let pills = $derived.by(() => {
    if (!camera || !width || !height) return [];
    const room = { width, height, top, bottom };
    const seen = groups.map((group) => ({ id: group.id, box: drawn(group) }));
    const taken = [...seen.map(({ box }) => box), ...avoid].map((box) => onScreen(box, camera));
    return [...outside(seen, camera, room)].flatMap(([side, { count, nearest }]) => {
      const spot = pillSpot(side, room, taken);
      return spot ? [{ side, count, nearest, spot }] : [];
    });
  });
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
  data-moving={moving || undefined}
  bind:clientWidth={width}
  bind:clientHeight={height}
>
  {#each pills as { side, count, nearest, spot } (side)}
    <span
      class="pill"
      data-side={side}
      style:inset-block-start={`${spot.y}px`}
      style:left={side === "right"
        ? undefined
        : `${side === "left" ? spot.x : spot.x + PILL.width / 2}px`}
      style:right={side === "right" ? `${width - spot.x - PILL.width}px` : undefined}
      style:block-size={`${PILL.height}px`}
    >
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
    display: flex;
    align-items: center;
    pointer-events: auto;
    animation: show var(--motion-base) var(--ease-out) both;
    transition: opacity var(--motion-fast) var(--ease-out);
  }

  .pills[data-moving] .pill {
    opacity: 0;
    pointer-events: none;
  }

  .pill[data-side="top"],
  .pill[data-side="bottom"] {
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
      transition: none;
    }
  }
</style>
