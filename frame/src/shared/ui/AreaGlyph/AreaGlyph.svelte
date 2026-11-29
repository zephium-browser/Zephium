<script lang="ts">
  import "./area-hue.css";
  import Icon from "../Icon/Icon.svelte";
  import { AREA_COLORS, AREA_SYMBOLS, type AreaIcon } from "./area-look";

  let {
    icon,
    color,
    size = 16,
  }: {
    icon: AreaIcon | null;
    color: number;
    size?: number;
  } = $props();
  const hue = $derived(Number.isInteger(color) && color >= 0 && color < AREA_COLORS ? color : 0);
  const symbol = $derived(
    icon?.kind === "symbol" ? (AREA_SYMBOLS[icon.index] ?? AREA_SYMBOLS[0]) : null,
  );
</script>

<!-- The mark a person gave the area, in the hue they chose: a glyph drawn in
     it, or an emoji as it is. An area without one shows nothing. -->
{#if icon !== null}<span
    class="space-glyph"
    data-space-hue={hue}
    data-kind={icon.kind}
    style:--glyph-size={`${size}px`}
    aria-hidden="true"
    >{#if icon.kind === "emoji"}<span class="emoji">{icon.text}</span>{:else if symbol}<Icon
        icon={symbol}
        {size}
        strokeWidth={size >= 24 ? 1.6 : 1.8}
      />{/if}</span
  >{/if}

<style>
  .space-glyph {
    display: grid;
    flex: none;
    inline-size: var(--glyph-size);
    block-size: var(--glyph-size);
    color: var(--space-ink);
    place-items: center;
  }

  .emoji {
    font-size: calc(var(--glyph-size) * 0.94);
    line-height: 1;
  }
</style>
