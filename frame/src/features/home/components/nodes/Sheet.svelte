<script lang="ts">
  import { getContext, type Snippet } from "svelte";
  import { canvasFar, thumbnail } from "$shared/canvas";
  import type { Picture } from "$domain/home";

  /**
   * A page as a sheet on the desk: its picture when native has one, drawn
   * into a canvas at the size it is seen and let go as it leaves; else a
   * quiet face its owner draws its mark on.
   */
  let {
    picture,
    width,
    height,
    dim = false,
    children,
  }: {
    picture: Picture | null;
    width: number;
    height: number;
    /** Nothing could be read: the face is drawn quieter. */
    dim?: boolean;
    children: Snippet;
  } = $props();
  const far = getContext<{ far: boolean } | undefined>(canvasFar);
  let missing = $state<string | null>(null);
  let shown = $derived(!!picture && missing !== picture);
  // Seen from far, the copy is half as wide: the same picture at the size it is seen.
  let decoded = $derived(far?.far ? Math.round(width / 2) : width);
</script>

<span
  class="sheet"
  class:dim
  class:pictured={shown}
  style:inline-size={`${width}px`}
  style:block-size={`${height}px`}
>
  {#if shown}
    <canvas
      class="picture"
      use:thumbnail={{ url: picture!, width: decoded, onmissing: () => (missing = picture) }}
    ></canvas>
  {:else}
    <span class="face">{@render children()}</span>
  {/if}
</span>

<style>
  .sheet {
    position: relative;
    display: block;
    flex: none;
    overflow: hidden;
    border-radius: var(--home-sheet-radius);
    background: var(--home-object);
    box-shadow: var(--shadow-home-object);
    isolation: isolate;
  }

  .pictured {
    background: var(--home-object);
  }

  .dim {
    background: var(--home-object);
  }

  .picture {
    display: block;
    inline-size: 100%;
    block-size: 100%;
    object-fit: cover;
    object-position: top;
  }

  .face {
    position: absolute;
    inset: 0;
    display: block;
  }
</style>
