<script lang="ts">
  import VoiceIsland from "../components/VoiceIsland.svelte";

  let {
    elsewhere = false,
    field = "address",
    ondone,
  }: {
    elsewhere?: boolean;
    field?: "address" | "password" | "none";
    ondone?: () => void;
  } = $props();
  let value = $state("");
</script>

{#if field === "address"}
  <form role="search"><input aria-label="Address" bind:value /></form>
{:else if field === "password"}
  <input aria-label="Password" type="password" bind:value />
{/if}
<output data-testid="value">{value}</output>
<VoiceIsland {elsewhere} {ondone} />
