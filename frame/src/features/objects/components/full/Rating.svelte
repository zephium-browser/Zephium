<script lang="ts">
  import * as m from "$shared/i18n/messages";
  import Star from "./Star.svelte";
  import { ratingParts, type Rating } from "../../lib/rating";
  /** A rating as it reads: "4.9 ★ (559)"; a ten-point score keeps its scale, "8.6/10 (40)". */
  let { rating }: { rating: Rating } = $props();
  const parts = $derived(ratingParts(rating));
  const said = $derived(
    parts.count
      ? m.work_pick_rated_count({ value: parts.value, max: rating.max, count: parts.count })
      : m.work_pick_rated({ value: parts.value, max: rating.max }),
  );
</script>

<span class="rating" role="img" aria-label={said} title={said}
  ><span class="value" aria-hidden="true"
    >{parts.value}{#if parts.scale}<span class="scale">{parts.scale}</span>{/if}</span
  >{#if !parts.scale}<span class="star" aria-hidden="true"><Star size={11} /></span
    >{/if}{#if parts.count}<span class="count" aria-hidden="true">({parts.count})</span>{/if}</span
>

<style>
  .rating {
    display: inline-flex;
    align-items: baseline;
    gap: 4px;
    white-space: nowrap;
    font-variant-numeric: tabular-nums;
  }

  .value {
    color: var(--color-text);
    font-weight: 600;
  }

  .scale,
  .count {
    color: var(--color-muted);
    font-weight: 400;
  }

  .star {
    display: inline-flex;
    align-self: center;
    color: var(--color-warning);
  }
</style>
