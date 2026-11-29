<script lang="ts">
  import Mark from "../nodes/Mark.svelte";

  /**
   * Where a page has no picture of its own, or none yet: a quiet field of its
   * site's colour with the site's mark on a small tile, never a bare letter
   * on grey and never words over it.
   */
  let {
    image,
    name,
    host,
    colour,
    mark = 28,
  }: {
    image: ImageData | null;
    name: string;
    host: string;
    colour: string | null;
    mark?: number;
  } = $props();
</script>

<span
  class="plate"
  class:tinted={!!colour}
  style:--tint={colour ?? undefined}
  style:--tile={`${Math.round(mark * 1.6)}px`}
  aria-hidden="true"
>
  <span class="tile"><Mark {image} {name} {host} size={mark} /></span>
</span>

<style>
  .plate {
    position: absolute;
    inset: 0;
    display: grid;
    place-items: center;
    background: color-mix(in oklab, var(--color-text) 4%, var(--home-object));
  }

  .plate.tinted {
    background: color-mix(in oklab, var(--tint) 14%, var(--home-object));
  }

  .tile {
    display: grid;
    place-items: center;
    inline-size: var(--tile);
    block-size: var(--tile);
    border-radius: 30%;
    background: var(--home-object);
    box-shadow: var(--shadow-home-object);
  }
</style>
