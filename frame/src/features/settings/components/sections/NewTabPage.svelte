<script lang="ts">
  import { onDestroy } from "svelte";
  import NewTabPageRow from "../NewTabPageRow.svelte";
  import { tabs } from "$domain/tabs";
  import { commands } from "$shared/ipc/bindings";
  import { retryImage } from "$session/newtab-background.svelte";
  import Button from "$shared/ui/Button";
  import * as m from "$shared/i18n/messages";
  import { preferences } from "$domain/preferences";
  import Select from "$shared/ui/Select";
  import PreferenceControl from "../PreferenceControl.svelte";
  import PreferenceRow from "../PreferenceRow.svelte";
  import PreferenceSwitch from "../PreferenceSwitch.svelte";
  import SettingsGroup from "$shared/ui/SettingsGroup";
  import SettingsRow from "$shared/ui/SettingsRow";

  let greeting = $derived(preferences.value("ui.newtab-greeting") === "true");
  let clock = $derived(
    !preferences.unread("ui.newtab-clock") && preferences.value("ui.newtab-clock") === "true",
  );
  let unreadImage = $derived(preferences.unread("ui.newtab-image"));

  let importing = $state(false);
  let resetting = $state(false);
  let destinationReset = $state(0);
  let failure = $state("");
  let live = true;
  onDestroy(() => {
    live = false;
  });
  let busy = $derived(importing || resetting || preferences.saving());
  let ownImage = $derived(preferences.value("ui.newtab-background") === "image");

  function confirmWallpaperPreference(key: preferences.PreferenceKey, expected: string) {
    if (preferences.saveFailed()) return false;
    if (preferences.value(key) === expected) return true;
    // The settings shell already reports native refusals. A skipped write
    // while another preference is saving does not set that error.
    failure = m.settings_save_error();
    return false;
  }

  async function importImage() {
    const owner = tabs.profile()?.id;
    if (!owner || busy || unreadImage) return;
    importing = true;
    failure = "";
    try {
      const result = await commands.mediaImport(owner);
      if (!live || tabs.profile()?.id !== owner) return;
      if (result.status !== "ok") {
        failure = m.ntp_image_failed();
        return;
      }
      if (result.data.kind === "cancelled") return;
      if (result.data.kind !== "imported") {
        failure = m.ntp_image_failed();
        return;
      }
      const content = result.data.record.draft.content;
      if (content.kind !== "media" || content.asset.kind !== "image") {
        failure = m.ntp_image_failed();
        return;
      }
      await preferences.set("ui.newtab-image", content.asset.digest);
      if (!live || tabs.profile()?.id !== owner) return;
      if (!confirmWallpaperPreference("ui.newtab-image", content.asset.digest)) return;
      retryImage();
      await preferences.set("ui.newtab-background", "image");
      if (!live || tabs.profile()?.id !== owner) return;
      confirmWallpaperPreference("ui.newtab-background", "image");
    } catch {
      if (live) failure = m.ntp_image_failed();
    } finally {
      importing = false;
    }
  }
  function chooseBackground(value: string) {
    if (busy || (value === "image" && unreadImage)) return;
    failure = "";
    if (value === "image" && !preferences.value("ui.newtab-image")) void importImage();
    else {
      retryImage();
      set("ui.newtab-background", value);
    }
  }
  async function reset() {
    if (busy) return;
    resetting = true;
    failure = "";
    try {
      if (!(await preferences.resetNewTab())) failure = m.about_reset_failed();
      else {
        destinationReset += 1;
        retryImage();
      }
    } finally {
      resetting = false;
    }
  }

  const set = (key: preferences.PreferenceKey, value: string) => void preferences.set(key, value);
</script>

<SettingsGroup title={m.ntp_destination()}>
  {#key destinationReset}<NewTabPageRow {resetting} />{/key}
</SettingsGroup>

<SettingsGroup title={m.ntp_background()}>
  <PreferenceRow id="ntp.background" preference="ui.newtab-background">
    <Select
      label={m.ntp_background()}
      labelHidden
      bind:value={() => preferences.value("ui.newtab-background"), chooseBackground}
      disabled={busy}
      options={[
        { value: "sky", label: m.ntp_sky() },
        { value: "image", label: m.ntp_own_image(), disabled: unreadImage },
      ]}
    />
  </PreferenceRow>
  {#if ownImage || unreadImage}
    <SettingsRow title={m.ntp_own_image()}>
      <PreferenceControl
        preference="ui.newtab-image"
        label={m.ntp_own_image()}
        focusFallback="ntp.background"
      >
        <Button size="compact" disabled={busy} onclick={() => void importImage()}
          >{m.ntp_choose_image()}</Button
        >
      </PreferenceControl>
    </SettingsRow>
  {/if}
  {#if ownImage}
    <PreferenceSwitch id="ntp.dim" preference="ui.newtab-dim" disabled={busy} />
  {/if}
</SettingsGroup>

<SettingsGroup title={m.settings_newtab_content()}>
  <PreferenceSwitch id="ntp.wordmark" preference="ui.newtab-wordmark" disabled={busy} />
  <PreferenceSwitch id="ntp.greeting" preference="ui.newtab-greeting" disabled={busy} />
  <PreferenceSwitch id="ntp.personalize" preference="ui.newtab-name" disabled={busy || !greeting} />
  <PreferenceSwitch id="ntp.clock" preference="ui.newtab-clock" disabled={busy} />
  <PreferenceRow id="ntp.clock-format" preference="ui.newtab-clock-format">
    <Select
      label={m.pref_ntp_clock_format()}
      labelHidden
      bind:value={
        () => preferences.value("ui.newtab-clock-format"),
        (value) => set("ui.newtab-clock-format", value)
      }
      disabled={busy || !clock}
      options={[
        { value: "system", label: m.pref_ntp_clock_format_option_0() },
        { value: "12h", label: m.pref_ntp_clock_format_option_1() },
        { value: "24h", label: m.pref_ntp_clock_format_option_2() },
      ]}
    />
  </PreferenceRow>
</SettingsGroup>

<SettingsGroup title={m.ntp_figures()}>
  <PreferenceSwitch
    id="ntp.trackers"
    preference="ui.newtab-trackers"
    description=""
    disabled={busy}
  />
  {#if preferences.enabled("time")}
    <PreferenceSwitch id="ntp.focus" preference="ui.newtab-focus" description="" disabled={busy} />
  {/if}
  {#if preferences.enabled("tasks")}
    <PreferenceSwitch id="ntp.tasks" preference="ui.newtab-tasks" disabled={busy} />
  {/if}
</SettingsGroup>

<SettingsGroup title={m.ntp_reset()}>
  <SettingsRow title={m.ntp_reset()} description={m.ntp_reset_help()}>
    <Button size="compact" disabled={busy} onclick={() => void reset()}>{m.ntp_reset()}</Button>
  </SettingsRow>
</SettingsGroup>
{#if failure}<p class="failure" role="alert">{failure}</p>{/if}

<style>
  .failure {
    margin: 0;
    color: var(--color-danger);
    font-size: var(--text-label);
  }
</style>
