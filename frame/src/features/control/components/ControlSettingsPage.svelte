<script lang="ts">
  import { commands } from "$shared/ipc/bindings";
  import { tabs } from "$domain/tabs";
  import * as m from "$shared/i18n/messages";
  import ControlSettings from "./ControlSettings.svelte";

  const profile = $derived(tabs.profile());
</script>

{#if profile && profile.kind !== "incognito"}
  {#key profile.id}<ControlSettings
      profile={profile.id}
      cliAction={async (install) =>
        (await (install ? commands.controlCliInstall() : commands.controlCliRemove())).status ===
        "ok"}
    />{/key}
{:else}
  <p role="status">{m.work_regular_profile()}</p>
{/if}
