<script lang="ts">
  import type { Component } from "svelte";
  import LazyView from "../LazyView.svelte";
  let {
    loader,
    loaderKey,
  }: { loader: () => Promise<{ default: Component<{ label: string }> }>; loaderKey?: object } =
    $props();
</script>

<LazyView
  {loader}
  {loaderKey}
  loadingLabel="Loading view"
  failureLabel="View unavailable"
  retryLabel="Retry"
>
  {#snippet children(View)}<View label="Ready" />{/snippet}
</LazyView>
