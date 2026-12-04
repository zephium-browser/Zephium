<script lang="ts">
  import type { Snippet } from "svelte";

  let {
    sites,
    spaces,
    compact = false,
  }: {
    /** The kept apps: a grid at full width, icons down the toolbar. */
    sites?: Snippet;
    /** The space switcher, under the kept apps. */
    spaces?: Snippet;
    compact?: boolean;
  } = $props();
</script>

<!--
  The foot of the column: the apps you keep, then the space the column holds.
  It settles last, once the list above it has.
-->
<footer class="dock" data-compact={compact} data-cascade style:--cascade={8}>
  {#if sites}<div class="dock-sites-slot" data-under-panel>{@render sites()}</div>{/if}
  {#if spaces && !compact}{@render spaces()}{/if}
</footer>

<style>
  .dock {
    flex: none;
    display: flex;
    flex-direction: column;
    gap: 6px;
    margin-block-start: 6px;
    padding: 0 var(--sidebar-inset) var(--sidebar-inset);
  }

  .dock-sites-slot:not(:has(> :not([hidden]))) {
    display: none;
  }

  .dock[data-compact="true"] {
    align-items: center;
    padding: 0;
    margin: 0;
  }

  .dock[data-compact="true"] .dock-sites-slot {
    display: contents;
  }
</style>
