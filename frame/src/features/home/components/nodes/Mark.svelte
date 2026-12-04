<script lang="ts">
  import { GlobalIcon } from "@hugeicons/core-free-icons";
  import FavIcon from "$shared/ui/FavIcon";
  import Icon from "$shared/ui/Icon";

  /**
   * A site's mark: its icon when native holds one, else a quiet globe. Never a
   * made-up letter or colour: nothing is asked of any address for it.
   */
  let { image, size }: { image: ImageData | null; name?: string; host?: string; size: number } =
    $props();
</script>

{#if image}
  <span class="mark" style:--size={`${size}px`}><FavIcon {image} {size} lit /></span>
{:else}
  <span class="mark globe" aria-hidden="true" style:--size={`${size}px`}
    ><Icon icon={GlobalIcon} size={Math.round(size * 0.72)} strokeWidth={1.5} /></span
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

  .globe {
    color: var(--color-faint);
  }
</style>
