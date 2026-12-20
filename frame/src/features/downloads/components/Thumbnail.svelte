<script lang="ts">
  import { prism } from "../lib/prism.svelte";

  /** A video's thumbnail. The privileged frame's CSP admits no remote
   *  images, so the address is fetched natively and shown as `data:`; until
   *  then, or when there is none, the frame keeps its quiet fill. */
  let { url }: { url: string | null | undefined } = $props();

  let src = $state<string | null>(null);

  $effect(() => {
    const wanted = url;
    src = null;
    let live = true;
    void prism.thumbnail(wanted).then((data) => {
      if (live) src = data;
    });
    return () => {
      live = false;
    };
  });
</script>

{#if src}<img {src} alt="" draggable="false" />{/if}

<style>
  img {
    display: block;
    width: 100%;
    height: 100%;
    object-fit: cover;
    animation: thumbnail-in var(--motion-fast) var(--ease-smooth);
  }

  @keyframes thumbnail-in {
    from {
      opacity: 0;
    }
  }

  @media (prefers-reduced-motion: reduce) {
    img {
      animation: none;
    }
  }

  :global(:root[data-reduce-motion="true"]) img {
    animation: none;
  }
</style>
