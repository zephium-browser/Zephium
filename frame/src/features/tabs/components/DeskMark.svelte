<script lang="ts">
  import Icon from "$shared/ui/Icon";
  import { AREA_SYMBOLS, DESK_MARK } from "$shared/ui/AreaGlyph";
  import { deskLook } from "../lib/desk-look.svelte";

  let { profile, desk, size = 16 }: { profile?: string; desk?: string; size?: number } = $props();

  const look = $derived(desk ? deskLook(profile, desk) : null);
  const symbol = $derived(
    look?.icon?.kind === "symbol" ? AREA_SYMBOLS[look.icon.index] : undefined,
  );
</script>

<!-- A desk is marked by what it is, in the column's own ink: the glyph a
     person chose for it, else the quiet desk frame. Never a coloured letter. -->
<span class="desk-mark" style:--desk-mark={`${size}px`} aria-hidden="true"
  ><Icon icon={symbol ?? DESK_MARK} {size} /></span
>

<style>
  .desk-mark {
    display: grid;
    flex: none;
    inline-size: var(--desk-mark);
    block-size: var(--desk-mark);
    color: var(--color-muted);
    place-items: center;
  }

  :global(:is(.tab-open[aria-current="page"], .rail-item[aria-current="page"]) .desk-mark) {
    color: var(--color-text);
  }
</style>
