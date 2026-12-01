<script lang="ts">
  import { createRawSnippet } from "svelte";
  import LazyView from "$shared/ui/LazyView";
  import { loadHome } from "$features/home";
  import { loadDesk, loadNewTab } from "$features/newtab";

  let { home = false }: { home?: boolean } = $props();
  const search = createRawSnippet(() => ({
    render: () => '<div class="dock"><input aria-label="Search" /></div>',
  }));
</script>

{#snippet canvas(inset: { top: number; foot: number })}<LazyView
    loader={loadHome}
    loadingLabel=""
    failureLabel=""
    retryLabel=""
    >{#snippet children(Home)}<Home top={inset.top} foot={inset.foot} />{/snippet}</LazyView
  >{/snippet}

{#if home}{#await loadDesk() then { default: Desk }}<Desk
      {search}
      {canvas}
      showingToday={false}
    />{/await}{:else}{#await loadNewTab() then { default: NewTab }}<NewTab
      {search}
      oncustomize={() => {}}
    />{/await}{/if}
