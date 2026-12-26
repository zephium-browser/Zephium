<script lang="ts" generics="P extends Record<string, unknown>">
  import type { Component, Snippet } from "svelte";
  import { ReloadIcon } from "@hugeicons/core-free-icons";
  import * as m from "$shared/i18n/messages";
  import IconButton from "$shared/ui/IconButton";

  let {
    label,
    loader,
    children,
  }: {
    label: string;
    loader: () => Promise<{ default: Component<P> }>;
    children: Snippet<[Component<P>]>;
  } = $props();

  let attempt = $state(0);
</script>

{#key attempt}
  {#await loader() then { default: View }}
    {@render children(View)}
  {:catch}
    <div class="retry" role="alert">
      <IconButton
        icon={ReloadIcon}
        label={`${label} — ${m.panel_load_failed()} ${m.panel_retry()}`}
        buttonSize={36}
        shape="circle"
        onclick={() => attempt++}
      />
    </div>
  {/await}
{/key}

<style>
  .retry {
    align-self: center;
    flex: none;
  }
</style>
