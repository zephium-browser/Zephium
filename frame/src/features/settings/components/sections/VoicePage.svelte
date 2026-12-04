<script lang="ts">
  import * as m from "$shared/i18n/messages";
  import { keymap } from "$domain/keymap";
  import { acceleratorKeys } from "$shared/lib/accelerator";
  import { IS_MAC } from "$shared/platform";
  import Button from "$shared/ui/Button";
  import SettingsGroup from "$shared/ui/SettingsGroup";
  import SettingsRow from "$shared/ui/SettingsRow";
  import AiVoiceRow from "../AiVoiceRow.svelte";
  import * as state from "../../lib/settings-state.svelte";

  const VOICE_KEY = "work.dictate";
  const keys = $derived.by(() => {
    const accelerator = keymap.all().find((entry) => entry.id === VOICE_KEY)?.accelerator;
    return accelerator ? acceleratorKeys(accelerator, IS_MAC) : [];
  });
</script>

<SettingsGroup title={m.voice_key_group()} description={m.voice_key_note()}>
  <SettingsRow
    title={m.voice_key_title()}
    description={keys.length ? m.voice_key_detail() : m.voice_key_unbound()}
    settingId="voice.key"
  >
    <div class="key">
      {#if keys.length}<span class="caps" aria-label={keys.join(" ")}
          >{#each keys as key, index (index)}<kbd>{key}</kbd>{/each}</span
        >{/if}
      <Button
        size="compact"
        variant="secondary"
        onclick={() => state.select("shortcuts", `keymap.${VOICE_KEY}`)}
        >{m.voice_key_change()}</Button
      >
    </div>
  </SettingsRow>
</SettingsGroup>

<AiVoiceRow />

<SettingsGroup title={m.voice_browse_group()} description={m.voice_browse_note()}>
  <SettingsRow
    title={m.voice_browse_title()}
    description={m.voice_browse_detail()}
    settingId="voice.browse"
  >
    <Button size="compact" variant="secondary" onclick={() => state.select("cloud")}
      >{m.shell_cloud()}</Button
    >
  </SettingsRow>
</SettingsGroup>

<style>
  .key {
    display: flex;
    flex: none;
    align-items: center;
    gap: 10px;
  }

  .caps {
    display: flex;
    gap: 4px;
  }

  kbd {
    display: grid;
    min-inline-size: 24px;
    block-size: 24px;
    padding-inline: 6px;
    box-sizing: border-box;
    border-radius: var(--radius-inset);
    background: var(--color-tile);
    box-shadow: var(--shadow-tile);
    color: var(--color-muted);
    font: inherit;
    font-size: var(--text-label);
    place-items: center;
  }
</style>
