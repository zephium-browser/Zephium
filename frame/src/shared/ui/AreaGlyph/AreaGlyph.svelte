<script lang="ts">
  import "./area-hue.css";
  import Icon from "../Icon/Icon.svelte";
  import { AREA_COLORS, AREA_SYMBOLS, type AreaIcon } from "./area-look";

  let {
    icon,
    color,
    size = 16,
    tile,
  }: {
    icon: AreaIcon | null;
    color: number;
    size?: number;
    /** Set, the mark stands on a filled tile in the hue: the chosen glyph, else this letter. */
    tile?: string;
  } = $props();
  const hue = $derived(Number.isInteger(color) && color >= 0 && color < AREA_COLORS ? color : 0);
  const symbol = $derived(
    icon?.kind === "symbol" ? (AREA_SYMBOLS[icon.index] ?? AREA_SYMBOLS[0]) : null,
  );
</script>

<!-- The mark a person gave the area, in the hue they chose: a glyph drawn in
     it, or an emoji as it is. An area without one shows nothing; a desk shows
     a tile in its hue carrying its glyph or its first letter. -->
{#if tile !== undefined}<span
    class="space-glyph space-tile"
    data-space-hue={hue}
    data-kind="tile"
    style:--glyph-size={`${size}px`}
    aria-hidden="true"
    >{#if symbol}<Icon icon={symbol} size={Math.round(size * 0.72)} strokeWidth={2} />{:else}<span
        class="letter"
        data-letter={tile}
      ></span>{/if}</span
  >{:else if icon !== null}<span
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

  .space-tile {
    border-radius: calc(var(--glyph-size) * 0.28);
    background: var(--space-fill);
    color: var(--avatar-ink);
  }

  .letter {
    display: block;
    font-size: calc(var(--glyph-size) * 0.62);
    font-weight: 650;
    line-height: 1;
    text-box: trim-both cap alphabetic;
  }

  .letter::before {
    content: attr(data-letter);
  }

  @media (forced-colors: active) {
    .space-tile {
      outline: 1px solid CanvasText;
      background: Canvas;
      color: CanvasText;
    }
  }
</style>
