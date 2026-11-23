<script lang="ts">
  import FavIcon from "$shared/ui/FavIcon";
  import { letterOf, softOf } from "../../lib/tint";

  /**
   * A site's mark: its icon when native holds one, else its letter on the
   * host's own soft colour. Nothing is asked of any address for it.
   */
  let {
    image,
    name,
    host,
    size,
  }: { image: ImageData | null; name: string; host: string; size: number } = $props();
  let letter = $derived(letterOf(name || host));
</script>

{#if image}
  <span class="mark icon" style:--size={`${size}px`}><FavIcon {image} {size} lit /></span>
{:else if letter}
  <span
    class="mark letter"
    data-soft={softOf(host || name)}
    aria-hidden="true"
    style:--size={`${size}px`}
    style:font-size={`${Math.round(size * 0.5)}px`}>{letter}</span
  >
{/if}

<style>
  .mark {
    display: grid;
    flex: none;
    place-items: center;
    inline-size: var(--size);
    block-size: var(--size);
  }

  .letter {
    border-radius: 30%;
    background: var(--soft);
    color: var(--soft-ink);
    font-weight: 650;
    line-height: 1;
  }

  [data-soft="sky"] {
    --soft: var(--color-soft-sky-wash);
    --soft-ink: var(--color-soft-sky-ink);
  }

  [data-soft="mint"] {
    --soft: var(--color-soft-mint-wash);
    --soft-ink: var(--color-soft-mint-ink);
  }

  [data-soft="lemon"] {
    --soft: var(--color-soft-lemon-wash);
    --soft-ink: var(--color-soft-lemon-ink);
  }

  [data-soft="peach"] {
    --soft: var(--color-soft-peach-wash);
    --soft-ink: var(--color-soft-peach-ink);
  }

  [data-soft="rose"] {
    --soft: var(--color-soft-rose-wash);
    --soft-ink: var(--color-soft-rose-ink);
  }

  [data-soft="lilac"] {
    --soft: var(--color-soft-lilac-wash);
    --soft-ink: var(--color-soft-lilac-ink);
  }
</style>
