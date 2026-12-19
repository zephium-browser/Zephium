<script lang="ts">
  import { untrack } from "svelte";
  import * as m from "$shared/i18n/messages";
  import { tabs } from "$domain/tabs";
  import { DownloadSession, displayDirectory } from "$domain/downloads";
  import SettingsGroup from "$shared/ui/SettingsGroup";
  import SettingsRow from "$shared/ui/SettingsRow";
  import Button from "$shared/ui/Button";
  import Switch from "$shared/ui/Switch";
  let profile = $derived(tabs.profile()?.id ?? "unbound");
  let session = $state.raw(untrack(() => new DownloadSession(profile)));
  let error = $derived(session.busy ? null : session.error);
  $effect(() => {
    const next = new DownloadSession(profile);
    session = next;
    void next.perform({ kind: "preferences" });
    return () => next.stop();
  });
</script>

<SettingsGroup
  title={m.section_downloads()}
  description={error === "unsupported"
    ? m.download_error_unsupported()
    : error
      ? m.download_error_unavailable()
      : undefined}
>
  <SettingsRow
    settingId="downloads.path"
    title={m.pref_downloads_path()}
    description={session.preferences?.directory
      ? displayDirectory(session.preferences.directory)
      : session.preferences
        ? m.download_default_directory()
        : error
          ? undefined
          : m.download_settings_loading()}
  >
    {#if !session.preferences && session.error && session.error !== "unsupported"}
      <Button disabled={session.busy} onclick={() => void session.perform({ kind: "preferences" })}
        >{m.surface_retry()}</Button
      >
    {:else}
      <Button
        disabled={session.busy || !session.preferences || !session.supported}
        onclick={() => void session.perform({ kind: "choose_directory" })}
        >{m.settings_choose_folder()}</Button
      >
    {/if}
  </SettingsRow>
  <SettingsRow
    settingId="downloads.ask"
    title={m.pref_downloads_ask()}
    description={session.siteDownloadsRequireConfirmation
      ? m.download_windows_confirmation_help()
      : m.pref_downloads_ask_help()}
  >
    <Switch
      label={m.pref_downloads_ask()}
      labelHidden
      checked={session.siteDownloadsRequireConfirmation ||
        (session.preferences?.ask_destination ?? false)}
      disabled={session.busy ||
        !session.preferences ||
        !session.supported ||
        session.siteDownloadsRequireConfirmation}
      onchange={(enabled) => void session.perform({ kind: "set_ask_destination", enabled })}
    />
  </SettingsRow>
</SettingsGroup>
