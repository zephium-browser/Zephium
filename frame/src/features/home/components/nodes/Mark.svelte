<script lang="ts">
  import { Globe02Icon } from "@hugeicons/core-free-icons";
  import FavIcon from "$shared/ui/FavIcon";
  import { favicons } from "$domain/favicons";

  /**
   * A site's mark: its icon when native holds one, else a quiet globe. Never
   * a letter: nothing is asked of any address for it.
   */
  let { image, size }: { image: ImageData | null; name?: string; host?: string; size: number } =
    $props();
</script>

<span class="mark" style:--size={`${size}px`}
  ><FavIcon {image} tone={favicons.imageTone(image)} {size} lit fallback={Globe02Icon} /></span
>

<style>
  .mark {
    display: grid;
    flex: none;
    place-items: center;
    inline-size: var(--size);
    block-size: var(--size);
    color: var(--color-faint);
  }
</style>
