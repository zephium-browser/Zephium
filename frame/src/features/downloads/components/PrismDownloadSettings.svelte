<script lang="ts">
  import {
    commands,
    type PrismSettings,
    type ToolView,
    type UpstreamStatus,
    type VideoPreset,
  } from "$shared/ipc/bindings";
  import Badge from "$shared/ui/Badge";
  import Button from "$shared/ui/Button";
  import Field from "$shared/ui/Field";
  import Select from "$shared/ui/Select";
  import SettingsGroup from "$shared/ui/SettingsGroup";
  import SettingsRow from "$shared/ui/SettingsRow";
  import Slider from "$shared/ui/Slider";
  import Switch from "$shared/ui/Switch";
  import * as m from "$shared/i18n/messages";
  import { prism } from "../lib/prism.svelte";
  import { AUDIO_PRESETS, VIDEO_PRESETS, presetLabel } from "../lib/prism-format";

  /** The Space's download-manager preferences, as four cards; each change
   *  saves at once. The fallback key is typed here and only ever sent. */
  let { profile }: { profile: string } = $props();

  $effect(() => {
    void profile;
    prism.init();
    void prism.load();
  });

  let s = $derived(prism.settings());
  let tools = $derived(prism.tools());
  let checking = $state(false);
  let upstream = $state<UpstreamStatus | null>(null);
  let upstreamFailed = $state(false);
  /** The address being edited; it follows the saved one until typed over. */
  let baseUrl = $derived(s?.fallback_api_base_url ?? "");
  let key = $state("");
  let keyBusy = $state(false);
  let keySaved = $state<"saved" | "removed" | "failed" | null>(null);

  async function save(patch: Partial<PrismSettings>) {
    const current = prism.settings();
    if (!current) return false;
    return prism.saveSettings({ ...current, ...patch });
  }

  const presetOptions = [...VIDEO_PRESETS, ...AUDIO_PRESETS].map((value) => ({
    value,
    label: presetLabel(value),
  }));

  const wholeNumber = (raw: string) => Math.max(0, Math.round(Number(raw) || 0));

  async function checkUpdates() {
    if (checking) return;
    checking = true;
    upstreamFailed = false;
    try {
      const [, status] = await Promise.all([
        commands.prismToolsCheckUpdates().catch(() => null),
        commands.prismUpstreamStatus().catch(() => null),
      ]);
      upstream = status;
      upstreamFailed = status === null;
    } finally {
      checking = false;
    }
  }

  function toolLine(tool: ToolView | undefined): string {
    if (!tool?.available) return m.prism_tool_missing();
    const version = tool.version ?? m.prism_tool_unknown_version();
    if (tool.update_available && tool.latest_version)
      return m.prism_tool_update_available({ version, latest: tool.latest_version });
    if (tool.latest_version) return m.prism_tool_up_to_date({ version });
    return version;
  }

  async function saveKey() {
    const typed = key.trim();
    if (!typed || keyBusy) return;
    keyBusy = true;
    try {
      const current = prism.settings();
      const ok =
        current !== null &&
        (await prism.saveSettings(current, { key: typed, keepKey: true })) &&
        prism.settings()?.has_fallback_api_key === true;
      keySaved = ok ? "saved" : "failed";
      if (ok) key = "";
    } finally {
      keyBusy = false;
    }
  }

  async function removeKey() {
    if (keyBusy) return;
    keyBusy = true;
    try {
      const current = prism.settings();
      const ok =
        current !== null &&
        (await prism.saveSettings(
          { ...current, fallback_api_enabled: false },
          { key: null, keepKey: false },
        ));
      keySaved = ok ? "removed" : "failed";
    } finally {
      keyBusy = false;
    }
  }
</script>

{#if s}
  <div class="prism-settings" data-prism-settings>
    <SettingsGroup title={m.prism_card_engine()} description={m.prism_card_engine_help()}>
      <SettingsRow
        settingId="downloads.prism.connections"
        title={m.prism_setting_connections()}
        description={m.prism_setting_connections_help()}
      >
        <Slider
          label={m.prism_setting_connections()}
          slim
          min={1}
          max={32}
          value={s.max_connections}
          oncommit={(value) => void save({ max_connections: value })}
        />
      </SettingsRow>
      <SettingsRow settingId="downloads.prism.concurrent" title={m.prism_setting_concurrent()}>
        <Slider
          label={m.prism_setting_concurrent()}
          slim
          min={1}
          max={10}
          value={s.max_concurrent}
          oncommit={(value) => void save({ max_concurrent: value })}
        />
      </SettingsRow>
      <SettingsRow
        settingId="downloads.prism.speed"
        title={m.prism_setting_speed()}
        description={m.prism_setting_speed_help()}
      >
        <Field
          label={m.prism_setting_speed()}
          labelHidden
          type="number"
          min="0"
          inputmode="numeric"
          value={String(s.speed_limit_kib)}
          onchange={(event) =>
            void save({ speed_limit_kib: wholeNumber(event.currentTarget.value) })}
        />
      </SettingsRow>
      <SettingsRow
        settingId="downloads.prism.accelerate"
        title={m.prism_setting_accelerate()}
        description={m.prism_setting_accelerate_help()}
      >
        <Switch
          label={m.prism_setting_accelerate()}
          labelHidden
          checked={s.accelerate_browser_downloads}
          onchange={(value) => void save({ accelerate_browser_downloads: value })}
        />
      </SettingsRow>
      <SettingsRow settingId="downloads.prism.min-size" title={m.prism_setting_min_size()}>
        <Field
          label={m.prism_setting_min_size()}
          labelHidden
          type="number"
          min="0"
          inputmode="numeric"
          disabled={!s.accelerate_browser_downloads}
          value={String(s.accelerate_min_mib)}
          onchange={(event) =>
            void save({ accelerate_min_mib: wholeNumber(event.currentTarget.value) })}
        />
      </SettingsRow>
    </SettingsGroup>

    <SettingsGroup title={m.prism_card_social()} description={m.prism_card_social_help()}>
      <SettingsRow settingId="downloads.prism.floating" title={m.prism_setting_floating()}>
        <Switch
          label={m.prism_setting_floating()}
          labelHidden
          checked={s.floating_button}
          onchange={(value) => void save({ floating_button: value })}
        />
      </SettingsRow>
      <SettingsRow settingId="downloads.prism.auto" title={m.prism_setting_auto()}>
        <Switch
          label={m.prism_setting_auto()}
          labelHidden
          checked={s.auto_download_on_button_click}
          onchange={(value) => void save({ auto_download_on_button_click: value })}
        />
      </SettingsRow>
      <SettingsRow settingId="downloads.prism.quality" title={m.prism_setting_quality()}>
        <Select
          label={m.prism_setting_quality()}
          labelHidden
          options={presetOptions}
          value={s.default_video_quality}
          onchange={(value) => void save({ default_video_quality: value as VideoPreset })}
        />
      </SettingsRow>
      <SettingsRow settingId="downloads.prism.subtitles" title={m.prism_picker_subtitles()}>
        <Switch
          label={m.prism_picker_subtitles()}
          labelHidden
          checked={s.subtitles}
          onchange={(value) => void save({ subtitles: value })}
        />
      </SettingsRow>
      <SettingsRow settingId="downloads.prism.cookies" title={m.prism_setting_cookies()}>
        <Switch
          label={m.prism_setting_cookies()}
          labelHidden
          checked={s.use_space_cookies_for_media}
          onchange={(value) => void save({ use_space_cookies_for_media: value })}
        />
      </SettingsRow>
      <SettingsRow
        settingId="downloads.prism.youtube-cookies"
        title={m.prism_setting_youtube_cookies()}
      >
        <Switch
          label={m.prism_setting_youtube_cookies()}
          labelHidden
          checked={s.youtube_space_cookies}
          onchange={(value) => void save({ youtube_space_cookies: value })}
        />
      </SettingsRow>
    </SettingsGroup>

    <SettingsGroup title={m.prism_card_tools()} description={m.prism_card_tools_help()}>
      <SettingsRow
        settingId="downloads.tools.ytdlp"
        title="yt-dlp"
        description={toolLine(tools?.yt_dlp)}
      >
        <Button
          size="compact"
          pending={prism.toolsInstalling()}
          disabled={!tools?.yt_dlp.managed && tools?.yt_dlp.available}
          onclick={() => void prism.updateTool("yt_dlp")}>{m.prism_tool_update()}</Button
        >
      </SettingsRow>
      <SettingsRow
        settingId="downloads.tools.ffmpeg"
        title="ffmpeg · ffprobe"
        description={`${toolLine(tools?.ffmpeg)} · ${toolLine(tools?.ffprobe)}`}
      >
        <Button
          size="compact"
          pending={prism.toolsInstalling()}
          onclick={() => void prism.updateTool("ffmpeg")}>{m.prism_tool_update()}</Button
        >
      </SettingsRow>
      <SettingsRow
        settingId="downloads.tools.prism"
        title={m.prism_upstream_title()}
        description={upstream
          ? upstream.update_available && upstream.latest_version
            ? m.prism_upstream_behind({
                pinned: upstream.pinned_version,
                commit: upstream.pinned_commit,
                latest: upstream.latest_version,
              })
            : m.prism_upstream_current({
                pinned: upstream.pinned_version,
                commit: upstream.pinned_commit,
              })
          : upstreamFailed
            ? m.prism_upstream_unreachable()
            : m.prism_upstream_unchecked()}
      >
        {#if upstream?.update_available}<Badge tone="warning">{m.prism_update_badge()}</Badge>{/if}
        {#if upstream}<a
            class="notes"
            href={upstream.release_notes_url}
            target="_blank"
            rel="noreferrer noopener">{m.prism_release_notes()}</a
          >{/if}
      </SettingsRow>
      <SettingsRow settingId="downloads.tools.check" title={m.prism_check_updates()}>
        {#if prism.toolsFailed()}<span class="failed" role="status"
            >{m.prism_tool_update_failed()}</span
          >{/if}
        <Button size="compact" pending={checking} onclick={() => void checkUpdates()}
          >{m.prism_check_updates()}</Button
        >
      </SettingsRow>
    </SettingsGroup>

    <SettingsGroup title={m.prism_card_fallback()} description={m.prism_card_fallback_help()}>
      <SettingsRow
        settingId="downloads.fallback.enabled"
        title={m.prism_fallback_enable()}
        description={s.has_fallback_api_key
          ? m.prism_fallback_enable_help()
          : m.prism_fallback_needs_key()}
      >
        <Switch
          label={m.prism_fallback_enable()}
          labelHidden
          checked={s.fallback_api_enabled}
          disabled={!s.has_fallback_api_key && !s.fallback_api_enabled}
          onchange={(value) => void save({ fallback_api_enabled: value })}
        />
      </SettingsRow>
      <SettingsRow
        settingId="downloads.fallback.base"
        title={m.prism_fallback_base()}
        description={m.prism_fallback_base_help()}
      >
        <Field
          label={m.prism_fallback_base()}
          labelHidden
          type="url"
          spellcheck={false}
          autocomplete="off"
          bind:value={baseUrl}
          onchange={() => void save({ fallback_api_base_url: baseUrl.trim() })}
        />
      </SettingsRow>
      <SettingsRow
        settingId="downloads.fallback.key"
        title={m.prism_fallback_key()}
        description={s.has_fallback_api_key
          ? m.prism_fallback_key_stored()
          : m.prism_fallback_key_help()}
      >
        <form
          class="key"
          onsubmit={(event) => {
            event.preventDefault();
            void saveKey();
          }}
        >
          <Field
            label={m.prism_fallback_key()}
            labelHidden
            type="password"
            spellcheck={false}
            autocomplete="off"
            placeholder={s.has_fallback_api_key ? "••••••••" : ""}
            bind:value={key}
          />
          <Button type="submit" size="compact" pending={keyBusy} disabled={!key.trim()}
            >{m.prism_fallback_key_save()}</Button
          >
          {#if s.has_fallback_api_key}<Button
              size="compact"
              variant="ghost"
              disabled={keyBusy}
              onclick={() => void removeKey()}>{m.prism_fallback_key_remove()}</Button
            >{/if}
        </form>
        {#if keySaved}<span class="key-status" data-tone={keySaved} role="status"
            >{keySaved === "saved"
              ? m.prism_fallback_key_saved()
              : keySaved === "removed"
                ? m.prism_fallback_key_removed()
                : m.prism_fallback_key_failed()}</span
          >{/if}
      </SettingsRow>
    </SettingsGroup>
  </div>
{:else if prism.failed()}
  <p class="unavailable" role="status">{m.prism_manager_unavailable()}</p>
{/if}

<style>
  .prism-settings {
    display: contents;
  }

  .key {
    display: flex;
    align-items: center;
    gap: 6px;
  }

  .key-status,
  .failed {
    font-size: var(--text-caption);
  }

  .key-status[data-tone="saved"],
  .key-status[data-tone="removed"] {
    color: var(--color-success);
  }

  .key-status[data-tone="failed"],
  .failed {
    color: var(--color-danger);
  }

  .notes {
    color: var(--color-accent);
    font-size: var(--text-label);
  }

  .unavailable {
    color: var(--color-muted);
  }
</style>
