<script lang="ts">
  import { tabs } from "$domain/tabs";
  import * as m from "$shared/i18n/messages";
  import ControlSettings from "./ControlSettings.svelte";

  const profile = $derived(tabs.profile());
</script>

{#if profile && profile.kind !== "incognito"}
  {#key profile.id}<ControlSettings profile={profile.id} />{/key}
{:else}
  <p role="status">{m.work_regular_profile()}</p>
{/if}
