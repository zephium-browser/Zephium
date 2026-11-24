<script lang="ts">
  import { loadDeskFace, loadDeskFull } from "$features/objects/desk";
  import type { AgentMade, AgentRequest } from "$domain/desk-agents";

  let {
    made,
    request = null,
  }: {
    made: AgentMade | null;
    /** Given, the thing is drawn at reading size; absent, as its face on the desk. */
    request?: AgentRequest | null;
  } = $props();
</script>

{#if request}{#await loadDeskFull() then { default: DeskFull }}<DeskFull
      {request}
      {made}
    />{/await}{:else if made}{#await loadDeskFace() then { default: DeskFace }}<DeskFace
      {made}
    />{/await}{/if}
