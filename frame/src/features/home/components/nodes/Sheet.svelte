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
    preview = null,
    width,
    height,
    children,
  }: {
    picture: Picture | null;
    preview?: Picture | null;
    width: number;
    height: number;
    children: Snippet;
  } = $props();
  const far = getContext<{ far: boolean } | undefined>(canvasFar);
  let unavailablePreview = $state<{ url: string; retryable: boolean } | null>(null);
  let missingPicture = $state<string | null>(null);
  let retriedPreview = $state<string | null>(null);
  let source = $derived(
    preview && unavailablePreview?.url !== preview
      ? preview
      : picture && missingPicture !== picture
        ? picture
        : null,
  );
  const image = (url: string, width: number, isPreview: boolean) => ({
    url,
    width,
    onmissing: () => {
      if (isPreview) unavailablePreview = { url, retryable: false };
      else missingPicture = url;
    },
    onretry: isPreview ? () => (unavailablePreview = { url, retryable: true }) : undefined,
  });
  function retryPreview() {
    if (
      preview &&
      unavailablePreview?.url === preview &&
      unavailablePreview.retryable &&
      retriedPreview !== preview
    ) {
      retriedPreview = preview;
      unavailablePreview = null;
    }
  }
  // Seen from far, the copy is half as wide: the same picture at the size it is seen.
  let decoded = $derived(far?.far ? Math.round(width / 2) : width);
</script>

<span
  class="sheet"
  role="presentation"
  style:inline-size={`${width}px`}
  style:block-size={`${height}px`}
  onpointerenter={retryPreview}
>
  {#if source}
    <canvas class="picture" use:thumbnail={image(source, decoded, source === preview)}></canvas>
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
