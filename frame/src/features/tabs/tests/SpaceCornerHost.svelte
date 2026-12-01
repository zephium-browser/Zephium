<script lang="ts">
  import type { ComponentProps } from "svelte";
  import { tabs } from "$domain/tabs";
  import SidebarBody from "../components/SidebarBody.svelte";
  import SpaceChip from "../components/SpaceChip.svelte";

  let props: ComponentProps<typeof SidebarBody> = $props();
  let spacePanelOpen = $state(false);
</script>

<SidebarBody {...props} {spacePanelOpen} />
{#if tabs.profile()?.kind !== "incognito"}<div class="corner">
    <SpaceChip onOpenChange={(open) => (spacePanelOpen = open)} />
  </div>{/if}

<style>
  .corner {
    position: fixed;
    inset-block-end: 12px;
    inset-inline-start: 60px;
  }
</style>
