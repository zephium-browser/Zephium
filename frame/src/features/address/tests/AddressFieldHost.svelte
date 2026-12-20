<script lang="ts">
  import AddressField from "../components/AddressField.svelte";

  let {
    compact = false,
    sidebarVisible = true,
    storeAction = true,
  }: { compact?: boolean; sidebarVisible?: boolean; storeAction?: boolean } = $props();
</script>

<AddressField {compact} {sidebarVisible} {storeAction}>
  {#snippet trailing(page)}
    <output data-trailing>{JSON.stringify(page)}</output>
  {/snippet}
</AddressField>
