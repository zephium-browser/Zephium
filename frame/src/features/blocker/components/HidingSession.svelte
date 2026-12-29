<script lang="ts">
  import { onDestroy } from "svelte";
  import { finishOnLeave, loadForHiding } from "../lib/site-commands";

  // The picker already owns the page while the bar is downloading. Opening
  // Settings can remove this whole column before the import settles.
  onDestroy(finishOnLeave());
</script>

{#await loadForHiding(() => import("./HidingBar.svelte")) then Bar}
  {#if Bar}<Bar />{/if}
{/await}
