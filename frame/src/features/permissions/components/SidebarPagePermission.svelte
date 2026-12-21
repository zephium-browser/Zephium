<script lang="ts">
  import { onMount } from "svelte";
  import { pagePermissions as permissions } from "$domain/permissions";
  import * as attention from "$session/attention.svelte";

  const loadPrompt = () => import("./PagePermissionPrompt.svelte");

  let prompt = $derived(permissions.prompt());
  $effect(() => {
    if (prompt?.in_sidebar) return attention.hold();
  });

  onMount(() => permissions.hostInSidebar());
</script>

{#if prompt?.in_sidebar}
  {#await loadPrompt() then { default: PagePermissionPrompt }}
    {#key `${prompt.profile_id}:${prompt.item_id}:${prompt.request_id}`}
      <PagePermissionPrompt {prompt} />
    {/key}
  {/await}
{/if}
