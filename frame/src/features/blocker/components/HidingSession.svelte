<script lang="ts">
  import { tabs } from "$domain/tabs";
  import { finishOnLeave, loadForHiding } from "../lib/site-commands";

  // The picker already owns the page while the bar is downloading. Opening
  // Settings can remove this whole column before the import settles.
  const finish = finishOnLeave();
  let page = $derived(`${tabs.activeId()} ${tabs.activeTab()?.url ?? ""}`);
  $effect(() => {
    void page;
    return finish;
  });
</script>

{#await loadForHiding(() => import("./HidingBar.svelte")) then Bar}
  {#if Bar}<Bar />{/if}
{/await}
