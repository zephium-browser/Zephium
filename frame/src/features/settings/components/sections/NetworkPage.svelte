<script lang="ts">
  import Tick02Icon from "@hugeicons/core-free-icons/Tick02Icon";
  import { onMount, tick } from "svelte";
  import * as m from "$shared/i18n/messages";
  import {
    commands,
    type DohPresetView,
    type NetworkConfigView,
    type NetworkScopeInput,
    type NetworkStateView,
    type NetworkTestResult,
  } from "$shared/ipc/bindings";
  import { tabs } from "$domain/tabs";
  import Badge from "$shared/ui/Badge";
  import Button from "$shared/ui/Button";
  import Chip from "$shared/ui/Chip";
  import Icon from "$shared/ui/Icon";
  import Toast from "$shared/ui/Toast";
  import Field from "$shared/ui/Field";
  import SegmentedControl from "$shared/ui/SegmentedControl";
  import Select from "$shared/ui/Select";
  import SettingsGroup from "$shared/ui/SettingsGroup";
  import SettingsRow from "$shared/ui/SettingsRow";
  import Switch from "$shared/ui/Switch";
  import DnsProviderLogo from "../DnsProviderLogo.svelte";

  const DEFAULT_BYPASS = "localhost;127.0.0.1;<-loopback>";

  let networkState = $state<NetworkStateView | null>(null);
  let loading = $state(true);
  let saving = $state(false);
  type ToastState = {
    tone: "neutral" | "success" | "danger";
    message: string;
    duration: number;
    restart: boolean;
  };
  let toast = $state<ToastState | null>(null);
  /** Draft signature at the last load/save/discard; the draft is dirty when it moves. */
  let savedSignature = $state("");
  let savedDns = $state({ mode: "system", presetId: "", nextdns: "", customUrl: "" });
  let pendingScope = $state<"global" | "space" | null>(null);
  let presetTag = $state("all");
  let presetGroup = $state<HTMLElement | null>(null);

  let activeScope = $state<"global" | "space">("global");
  /** What the scope control shows; reset when a switch is refused so it never lies. */
  let scopeSelection = $state("global");
  let spaceInheritGlobal = $state(true);

  // DNS draft fields
  let dnsMode = $state<"system" | "preset" | "custom">("system");
  let dnsFallback = $state<"automatic" | "secure">("automatic");
  let dnsPresetId = $state("cloudflare");
  let nextdnsProfileId = $state("");
  let customDohUrl = $state("");
  let presetFilter = $state("");

  // Proxy draft fields
  let proxyMode = $state<"system" | "direct" | "manual" | "pac_url">("system");
  let proxyProtocol = $state<"http" | "https" | "socks4" | "socks5">("http");
  let proxyHost = $state("");
  let proxyPort = $state("8080");
  let proxyBypass = $state(DEFAULT_BYPASS);
  let authExpanded = $state(false);
  let proxyUsername = $state("");
  let proxyPassword = $state("");
  let hasStoredPassword = $state(false);
  let clearStoredPassword = $state(false);
  let remoteDnsOverSocks5 = $state(false);
  let pacUrl = $state("");

  // Diagnostic probes
  let testingDns = $state(false);
  let dnsTestResult = $state<NetworkTestResult | null>(null);
  let testingProxy = $state(false);
  let proxyTestResult = $state<NetworkTestResult | null>(null);

  let activeSpaceId = $derived(tabs.activeSpace()?.id ?? networkState?.active_space_id ?? null);
  let activeSpaceName = $derived(
    tabs.activeSpace()?.name ?? networkState?.active_space_name ?? null,
  );
  let canOverrideSpace = $derived(
    Boolean(activeSpaceId && activeSpaceName && !networkState?.active_space_private),
  );
  let pendingRestart = $derived(
    activeScope === "space"
      ? (networkState?.space_pending_restart ?? false)
      : (networkState?.pending_restart ?? false),
  );

  let presets = $derived(networkState?.presets ?? []);
  let filteredPresets = $derived.by(() => {
    const q = presetFilter.trim().toLowerCase();
    return presets.filter(
      (p) =>
        (presetTag === "all" || p.tags.includes(presetTag)) &&
        (!q ||
          p.name.toLowerCase().includes(q) ||
          p.summary.toLowerCase().includes(q) ||
          p.tags.some((t) => t.toLowerCase().includes(q))),
    );
  });
  let selectedPreset = $derived<DohPresetView | null>(
    presets.find((p) => p.id === dnsPresetId) ?? null,
  );
  let editingDisabled = $derived(activeScope === "space" && spaceInheritGlobal);

  const TAG_FILTERS = ["Fast", "Privacy", "Security", "Adblock", "Family"];

  function currentSignature(): string {
    return JSON.stringify([
      activeScope,
      spaceInheritGlobal,
      dnsMode,
      dnsFallback,
      dnsPresetId,
      nextdnsProfileId.trim(),
      customDohUrl.trim(),
      proxyMode,
      proxyProtocol,
      proxyHost.trim(),
      proxyPort.trim(),
      proxyBypass.trim(),
      proxyUsername.trim(),
      proxyPassword.length > 0,
      clearStoredPassword,
      remoteDnsOverSocks5,
      pacUrl.trim(),
    ]);
  }

  function markSaved() {
    savedSignature = currentSignature();
    savedDns = {
      mode: dnsMode,
      presetId: dnsMode === "preset" ? dnsPresetId : "",
      nextdns: dnsMode === "preset" ? nextdnsProfileId.trim() : "",
      customUrl: dnsMode === "custom" ? customDohUrl.trim() : "",
    };
  }

  // Reading the draft fields makes this reactive to every edit.
  let isDirty = $derived(
    !loading && savedSignature !== "" && currentSignature() !== savedSignature,
  );
  let dnsMatchesSaved = $derived(
    dnsMode === savedDns.mode &&
      (dnsMode !== "preset" ||
        (dnsPresetId === savedDns.presetId && nextdnsProfileId.trim() === savedDns.nextdns)) &&
      (dnsMode !== "custom" || customDohUrl.trim() === savedDns.customUrl),
  );
  let dnsStatus = $derived<{ label: string; tone: "success" | "warning" }>(
    !dnsMatchesSaved
      ? { label: m.network_dns_status_unsaved(), tone: "warning" }
      : pendingRestart
        ? { label: m.network_dns_status_saved_restart(), tone: "warning" }
        : { label: m.network_dns_status_saved(), tone: "success" },
  );

  function hostOf(url: string): string {
    try {
      return new URL(url).host;
    } catch {
      return "";
    }
  }

  let summary = $derived.by(() => {
    if (dnsMode === "preset" && selectedPreset) {
      return {
        logo: selectedPreset.id,
        title: selectedPreset.name,
        subtitle: hostOf(selectedPreset.endpoint),
        tags: selectedPreset.tags,
      };
    }
    if (dnsMode === "custom") {
      return {
        logo: "custom",
        title: m.network_dns_custom_provider(),
        subtitle: hostOf(customDohUrl.trim()),
        tags: [] as string[],
      };
    }
    return {
      logo: "system",
      title: m.network_dns_system_provider(),
      subtitle: "",
      tags: [] as string[],
    };
  });

  function latencyText(ms: number | null): string {
    return ms === null || ms < 1 ? m.network_test_latency_lt1() : m.network_test_latency_ms({ ms });
  }

  function testMessage(result: NetworkTestResult): string {
    if (result.ok) {
      const latency = latencyText(result.latency_ms);
      if (result.kind === "system_dns") return m.network_test_ok_system({ latency });
      if (result.kind === "doh") {
        return m.network_test_ok_doh({
          provider: result.provider_label ?? m.network_dns_custom_provider(),
          latency,
        });
      }
      return m.network_test_ok_proxy({ latency });
    }
    switch (result.error_kind) {
      case "timeout":
        return m.network_test_err_timeout();
      case "tls_error":
        return m.network_test_err_tls();
      case "unreachable":
        return m.network_test_err_unreachable();
      case "auth_required":
        return m.network_test_err_auth();
      case "http_status":
        return m.network_test_err_http({ status: result.http_status ?? 0 });
      case "invalid_url":
        return m.network_test_err_invalid_url();
      case "empty_response":
        return m.network_test_err_empty();
      case "invalid_response":
        return m.network_test_err_invalid_response();
      case "invalid_config":
        return m.network_test_err_config();
      case "unauthorized":
        return m.network_test_err_unauthorized();
      default:
        return m.network_test_err_other();
    }
  }

  /** A bounded, single-line reason from a rejected IPC call; never a stack. */
  function reasonOf(err: unknown): string {
    const text = err instanceof Error ? err.message : typeof err === "string" ? err : "";
    return text.replace(/\s+/g, " ").trim().slice(0, 160);
  }

  function showError(base: string, detail?: string | null) {
    const reason = detail?.trim();
    toast = {
      tone: "danger",
      message: reason ? `${base} ${reason}` : base,
      duration: 0,
      restart: false,
    };
  }

  function restartNeeded(state: NetworkStateView): boolean {
    return activeScope === "space" ? state.space_pending_restart : state.pending_restart;
  }

  let activeSummary = $derived.by(() => {
    const effective = networkState?.effective;
    if (!effective) return "";
    const dnsLabel =
      effective.dns.mode === "system"
        ? "DNS: System"
        : effective.dns.mode === "preset"
          ? `DNS: ${presets.find((p) => p.id === effective.dns.preset_id)?.name ?? "DoH"}`
          : `DNS: Custom DoH`;
    const proxyLabel =
      effective.proxy.mode === "system"
        ? "Proxy: System"
        : effective.proxy.mode === "direct"
          ? "Proxy: Direct"
          : effective.proxy.mode === "pac_url"
            ? "Proxy: PAC"
            : `Proxy: ${effective.proxy.protocol.toUpperCase()} ${effective.proxy.host}:${effective.proxy.port}`;
    return `${dnsLabel} · ${proxyLabel}`;
  });

  function applyConfigToDraft(cfg: NetworkConfigView) {
    dnsMode = cfg.dns.mode === "preset" || cfg.dns.mode === "custom" ? cfg.dns.mode : "system";
    dnsFallback = cfg.dns.fallback === "secure" ? "secure" : "automatic";
    dnsPresetId = cfg.dns.preset_id ?? "cloudflare";
    nextdnsProfileId = cfg.dns.nextdns_profile_id ?? "";
    customDohUrl = cfg.dns.custom_url ?? "";

    proxyMode =
      cfg.proxy.mode === "direct" || cfg.proxy.mode === "manual" || cfg.proxy.mode === "pac_url"
        ? cfg.proxy.mode
        : "system";
    proxyProtocol =
      cfg.proxy.protocol === "https" ||
      cfg.proxy.protocol === "socks4" ||
      cfg.proxy.protocol === "socks5"
        ? cfg.proxy.protocol
        : "http";
    proxyHost = cfg.proxy.host ?? "";
    proxyPort = String(cfg.proxy.port || 8080);
    proxyBypass = cfg.proxy.bypass_list || DEFAULT_BYPASS;
    proxyUsername = cfg.proxy.username ?? "";
    proxyPassword = "";
    hasStoredPassword = cfg.proxy.has_password;
    clearStoredPassword = false;
    authExpanded = Boolean(cfg.proxy.username || cfg.proxy.has_password);
    remoteDnsOverSocks5 = cfg.proxy.remote_dns_over_socks5;
    pacUrl = cfg.proxy.pac_url ?? "";
  }

  function hydrateDraftForScope(nextState: NetworkStateView, scope: "global" | "space") {
    if (scope === "space") {
      if (nextState.space_override) {
        spaceInheritGlobal = false;
        applyConfigToDraft(nextState.space_override);
      } else {
        spaceInheritGlobal = true;
        applyConfigToDraft(nextState.global);
      }
    } else {
      applyConfigToDraft(nextState.global);
    }
    markSaved();
  }

  async function load() {
    loading = true;
    try {
      const next = await commands.networkStateGet(activeSpaceId);
      if (next) {
        networkState = next;
        hydrateDraftForScope(next, activeScope);
      } else {
        showError(m.network_error_load());
      }
    } catch (err) {
      showError(m.network_error_load(), reasonOf(err));
    } finally {
      loading = false;
    }
  }

  onMount(() => {
    void load();
  });

  function applyScope(target: "global" | "space") {
    activeScope = target;
    scopeSelection = target;
    pendingScope = null;
    toast = null;
    dnsTestResult = null;
    proxyTestResult = null;
    proxyPassword = "";
    if (networkState) hydrateDraftForScope(networkState, target);
  }

  function switchScope(next: string) {
    const target = next === "space" ? "space" : "global";
    if (target === activeScope) return;
    // Never throw unsaved edits away silently.
    if (isDirty) {
      pendingScope = target;
      scopeSelection = activeScope;
      return;
    }
    applyScope(target);
  }

  function discardChanges() {
    pendingScope = null;
    proxyPassword = "";
    dnsTestResult = null;
    proxyTestResult = null;
    if (networkState) hydrateDraftForScope(networkState, activeScope);
  }

  function selectPreset(id: string) {
    dnsPresetId = id;
    dnsTestResult = null;
  }

  async function onPresetKeydown(event: KeyboardEvent) {
    const forward = event.key === "ArrowDown" || event.key === "ArrowRight";
    const backward = event.key === "ArrowUp" || event.key === "ArrowLeft";
    const list = filteredPresets;
    if ((!forward && !backward) || list.length === 0 || editingDisabled || saving) return;
    event.preventDefault();
    const current = list.findIndex((p) => p.id === dnsPresetId);
    const nextIndex =
      current < 0
        ? forward
          ? 0
          : list.length - 1
        : (current + (forward ? 1 : -1) + list.length) % list.length;
    const next = list[nextIndex];
    if (!next) return;
    selectPreset(next.id);
    await tick();
    presetGroup?.querySelector<HTMLElement>(`[data-preset="${next.id}"]`)?.focus();
  }

  function buildScopeInput(): NetworkScopeInput {
    if (activeScope === "space" && activeSpaceId) {
      return { kind: "space", space_id: activeSpaceId };
    }
    return { kind: "global" };
  }

  function buildDnsInput() {
    return {
      mode: dnsMode,
      fallback: dnsFallback,
      preset_id: dnsMode === "preset" ? dnsPresetId : null,
      nextdns_profile_id:
        dnsMode === "preset" && selectedPreset?.requires_profile_id
          ? nextdnsProfileId.trim()
          : null,
      custom_url: dnsMode === "custom" ? customDohUrl.trim() : null,
    };
  }

  function parsePortNumber(): number {
    const parsed = Number.parseInt(proxyPort.trim(), 10);
    if (!Number.isFinite(parsed) || parsed < 0 || parsed > 65535) return 0;
    return parsed;
  }

  function buildProxyInput() {
    const passwordPayload = clearStoredPassword
      ? ""
      : proxyPassword.length > 0
        ? proxyPassword
        : null;
    return {
      mode: proxyMode,
      protocol: proxyProtocol,
      host: proxyHost.trim(),
      port: parsePortNumber(),
      bypass_list: proxyBypass.trim(),
      username: proxyUsername.trim(),
      password: passwordPayload,
      keep_existing_password:
        !clearStoredPassword && proxyPassword.length === 0 && hasStoredPassword,
      remote_dns_over_socks5: proxyProtocol === "socks5" && remoteDnsOverSocks5,
      pac_url: pacUrl.trim(),
    };
  }

  async function save(event?: Event) {
    event?.preventDefault();
    if (saving || !isDirty) return;
    saving = true;
    toast = null;
    try {
      const result = await commands.networkConfigSave({
        scope: buildScopeInput(),
        inherit_global: activeScope === "space" && spaceInheritGlobal,
        dns: buildDnsInput(),
        proxy: buildProxyInput(),
      });
      if (!result.ok) {
        showError(m.network_error_save(), result.error);
        return;
      }
      proxyPassword = "";
      const restart = result.state ? restartNeeded(result.state) : false;
      if (result.state) {
        networkState = result.state;
        hydrateDraftForScope(result.state, activeScope);
      }
      toast = restart
        ? {
            tone: "success",
            message: m.network_toast_saved_restart(),
            duration: 0,
            restart: true,
          }
        : { tone: "success", message: m.network_toast_saved(), duration: 5000, restart: false };
    } catch (err) {
      showError(m.network_error_save(), reasonOf(err));
    } finally {
      saving = false;
    }
  }

  async function resetDefaults() {
    if (saving) return;
    saving = true;
    toast = null;
    pendingScope = null;
    dnsTestResult = null;
    proxyTestResult = null;
    try {
      const result = await commands.networkConfigReset(buildScopeInput());
      if (!result.ok) {
        showError(m.network_error_reset(), result.error);
        return;
      }
      proxyPassword = "";
      const restart = result.state ? restartNeeded(result.state) : false;
      if (result.state) {
        networkState = result.state;
        hydrateDraftForScope(result.state, activeScope);
      }
      toast = {
        tone: "success",
        message: m.network_toast_reset(),
        duration: restart ? 0 : 5000,
        restart,
      };
    } catch (err) {
      showError(m.network_error_reset(), reasonOf(err));
    } finally {
      saving = false;
    }
  }

  async function runDnsTest() {
    if (testingDns) return;
    testingDns = true;
    dnsTestResult = null;
    try {
      dnsTestResult = await commands.networkTestDns(buildDnsInput());
    } catch {
      dnsTestResult = null;
      showError(m.network_test_failed_dns());
    } finally {
      testingDns = false;
    }
  }

  async function runProxyTest() {
    if (testingProxy) return;
    testingProxy = true;
    proxyTestResult = null;
    try {
      proxyTestResult = await commands.networkTestProxy(buildProxyInput(), buildScopeInput());
    } catch {
      proxyTestResult = null;
      showError(m.network_test_failed_proxy());
    } finally {
      testingProxy = false;
    }
  }

  async function restartBrowser() {
    await commands.appRelaunch();
  }
</script>

<div class="network-page" data-setting="network.root">
  {#if canOverrideSpace}
    <div class="scope-bar">
      <SegmentedControl
        label="Network scope"
        bind:value={scopeSelection}
        options={[
          { value: "global", label: m.network_scope_global() },
          {
            value: "space",
            label: m.network_scope_space({ name: activeSpaceName ?? "Space" }),
          },
        ]}
        onchange={switchScope}
      />
      {#if activeScope === "space"}
        <SegmentedControl
          label="Space override"
          size="compact"
          value={spaceInheritGlobal ? "inherit" : "custom"}
          options={[
            { value: "inherit", label: m.network_space_inherit() },
            { value: "custom", label: m.network_space_custom() },
          ]}
          onchange={(val) => {
            spaceInheritGlobal = val === "inherit";
            if (spaceInheritGlobal && networkState) applyConfigToDraft(networkState.global);
          }}
        />
      {/if}
    </div>
    {#if pendingScope}
      <div class="scope-guard" role="alertdialog" aria-label={m.network_unsaved_switch_prompt()}>
        <span>{m.network_unsaved_switch_prompt()}</span>
        <div class="scope-guard-actions">
          <Button variant="danger" onclick={() => applyScope(pendingScope ?? "global")}>
            {m.network_unsaved_switch_confirm()}
          </Button>
          <Button variant="ghost" onclick={() => (pendingScope = null)}>
            {m.network_unsaved_keep()}
          </Button>
        </div>
      </div>
    {/if}
  {/if}

  <div class="status-banner" role="status">
    <div class="status-copy">
      <div class="status-line">
        <span class="status-summary">{loading ? "Loading…" : activeSummary}</span>
        {#if pendingRestart}
          <Badge tone="warning" dot>{m.network_pending_restart()}</Badge>
        {/if}
        {#if isDirty}
          <Badge tone="warning" dot>{m.network_bar_dirty()}</Badge>
        {/if}
      </div>
    </div>
    <div class="status-actions">
      {#if pendingRestart}
        <Button variant="primary" onclick={() => void restartBrowser()}>
          {m.network_restart_action()}
        </Button>
      {/if}
      <Button variant="ghost" disabled={saving || loading} onclick={() => void resetDefaults()}>
        {m.network_reset_defaults()}
      </Button>
    </div>
  </div>

  <form class="network-form" onsubmit={(e) => void save(e)}>
    <SettingsGroup title={m.network_dns_title()} description={m.network_dns_desc()}>
      <SettingsRow settingId="network.dns.mode" title={m.network_dns_mode()}>
        <SegmentedControl
          label={m.network_dns_mode()}
          size="compact"
          value={dnsMode}
          disabled={editingDisabled || saving}
          options={[
            { value: "system", label: m.network_dns_mode_system() },
            { value: "preset", label: m.network_dns_mode_preset() },
            { value: "custom", label: m.network_dns_mode_custom() },
          ]}
          onchange={(v) => {
            dnsMode = v as "system" | "preset" | "custom";
            dnsTestResult = null;
          }}
        />
      </SettingsRow>

      <div class="dns-summary" data-testid="dns-summary">
        <DnsProviderLogo id={summary.logo} size={32} />
        <div class="dns-summary-text">
          <span class="dns-summary-title">{summary.title}</span>
          {#if summary.subtitle}<span class="dns-summary-sub">{summary.subtitle}</span>{/if}
        </div>
        <span class="dns-summary-tags">
          {#each summary.tags as tag (tag)}<Badge>{tag}</Badge>{/each}
        </span>
        <Badge tone={dnsStatus.tone} dot>{dnsStatus.label}</Badge>
      </div>

      {#if dnsMode === "preset"}
        <div class="preset-section">
          <Field
            label={m.network_dns_search_presets()}
            labelHidden
            placeholder={m.network_dns_search_presets()}
            bind:value={presetFilter}
            disabled={editingDisabled || saving}
          />
          <div class="tag-filters">
            <Chip
              label={m.network_dns_filter_all()}
              selected={presetTag === "all"}
              onclick={() => (presetTag = "all")}
            />
            {#each TAG_FILTERS as tag (tag)}
              <Chip label={tag} selected={presetTag === tag} onclick={() => (presetTag = tag)} />
            {/each}
          </div>
          <div
            class="preset-list"
            role="radiogroup"
            aria-label={m.network_dns_presets_label()}
            tabindex="-1"
            bind:this={presetGroup}
            onkeydown={(e) => void onPresetKeydown(e)}
          >
            {#each filteredPresets as preset, index (preset.id)}
              {@const selected = dnsPresetId === preset.id}
              {@const savedRow =
                savedDns.mode === "preset" && savedDns.presetId === preset.id && !selected}
              <button
                type="button"
                role="radio"
                class="preset-row"
                data-preset={preset.id}
                aria-checked={selected}
                tabindex={selected ||
                (index === 0 && !filteredPresets.some((p) => p.id === dnsPresetId))
                  ? 0
                  : -1}
                disabled={editingDisabled || saving}
                onclick={() => selectPreset(preset.id)}
              >
                <span class="indicator" aria-hidden="true">
                  {#if selected}<Icon icon={Tick02Icon} size={12} />{/if}
                </span>
                <DnsProviderLogo id={preset.id} size={28} />
                <span class="preset-text">
                  <span class="preset-name">{preset.name}</span>
                  <span class="preset-summary">{preset.summary}</span>
                </span>
                <span class="preset-tags">
                  {#each preset.tags as tag (tag)}<Badge>{tag}</Badge>{/each}
                </span>
                <span class="preset-state">
                  {#if selected}
                    <Badge tone="accent">✓ {m.network_dns_tag_selected()}</Badge>
                  {:else if savedRow}
                    <Badge>{m.network_dns_tag_saved()}</Badge>
                  {/if}
                </span>
              </button>
            {:else}
              <p class="preset-empty">{m.network_dns_no_match()}</p>
            {/each}
          </div>
        </div>

        {#if selectedPreset?.requires_profile_id}
          <SettingsRow
            settingId="network.dns.nextdns"
            title={m.network_dns_nextdns_id()}
            description={m.network_dns_nextdns_help()}
          >
            <Field
              label={m.network_dns_nextdns_id()}
              labelHidden
              placeholder="abc123"
              maxlength={32}
              autocomplete="off"
              spellcheck={false}
              bind:value={nextdnsProfileId}
              disabled={editingDisabled || saving}
            />
          </SettingsRow>
        {/if}
      {/if}

      {#if dnsMode === "custom"}
        <SettingsRow
          settingId="network.dns.custom"
          title={m.network_dns_custom_url()}
          description={m.network_dns_custom_help()}
        >
          <Field
            label={m.network_dns_custom_url()}
            labelHidden
            placeholder="https://dns.example.com/dns-query"
            maxlength={512}
            autocomplete="off"
            spellcheck={false}
            bind:value={customDohUrl}
            disabled={editingDisabled || saving}
          />
        </SettingsRow>
      {/if}

      {#if dnsMode !== "system"}
        <SettingsRow
          settingId="network.dns.fallback"
          title={m.network_dns_fallback()}
          description={m.network_dns_fallback_help()}
        >
          <Switch
            label={m.network_dns_fallback()}
            labelHidden
            checked={dnsFallback === "automatic"}
            disabled={editingDisabled || saving}
            onchange={(checked) => {
              dnsFallback = checked ? "automatic" : "secure";
            }}
          />
        </SettingsRow>
      {/if}

      <div class="probe-row">
        <Button
          pending={testingDns}
          disabled={loading || testingDns}
          onclick={() => void runDnsTest()}
        >
          {m.network_test_dns()}
        </Button>
        {#if dnsTestResult}
          <span
            class="probe-result"
            data-ok={dnsTestResult.ok}
            role={dnsTestResult.ok ? "status" : "alert"}
          >
            {testMessage(dnsTestResult)}
          </span>
        {/if}
      </div>
      <p class="probe-caption">{m.network_test_dns_caption()}</p>
    </SettingsGroup>

    <SettingsGroup title={m.network_proxy_title()} description={m.network_proxy_desc()}>
      <SettingsRow settingId="network.proxy.mode" title={m.network_proxy_mode()}>
        <SegmentedControl
          label={m.network_proxy_mode()}
          size="compact"
          value={proxyMode}
          disabled={editingDisabled || saving}
          options={[
            { value: "system", label: m.network_proxy_mode_system() },
            { value: "direct", label: m.network_proxy_mode_direct() },
            { value: "manual", label: m.network_proxy_mode_manual() },
            { value: "pac_url", label: m.network_proxy_mode_pac() },
          ]}
          onchange={(v) => {
            proxyMode = v as "system" | "direct" | "manual" | "pac_url";
            proxyTestResult = null;
          }}
        />
      </SettingsRow>

      {#if proxyMode === "manual"}
        <SettingsRow settingId="network.proxy.protocol" title={m.network_proxy_protocol()}>
          <Select
            label={m.network_proxy_protocol()}
            labelHidden
            value={proxyProtocol}
            disabled={editingDisabled || saving}
            options={[
              { value: "http", label: "HTTP" },
              { value: "https", label: "HTTPS" },
              { value: "socks4", label: "SOCKS4" },
              { value: "socks5", label: "SOCKS5" },
            ]}
            onchange={(v) => {
              proxyProtocol = v as "http" | "https" | "socks4" | "socks5";
            }}
          />
        </SettingsRow>

        <div class="host-port-row">
          <Field
            label={m.network_proxy_host()}
            placeholder="127.0.0.1 or [::1] or proxy.example.com"
            autocomplete="off"
            spellcheck={false}
            bind:value={proxyHost}
            disabled={editingDisabled || saving}
          />
          <Field
            label={m.network_proxy_port()}
            placeholder="8080"
            inputmode="numeric"
            maxlength={5}
            bind:value={proxyPort}
            disabled={editingDisabled || saving}
          />
        </div>

        <SettingsRow
          settingId="network.proxy.bypass"
          title={m.network_proxy_bypass()}
          description={m.network_proxy_bypass_help()}
        >
          <Field
            label={m.network_proxy_bypass()}
            labelHidden
            placeholder={DEFAULT_BYPASS}
            autocomplete="off"
            spellcheck={false}
            bind:value={proxyBypass}
            disabled={editingDisabled || saving}
          />
        </SettingsRow>

        {#if proxyProtocol === "socks5"}
          <SettingsRow
            settingId="network.proxy.remote_dns"
            title={m.network_proxy_remote_dns()}
            description={m.network_proxy_remote_dns_help()}
          >
            <Switch
              label={m.network_proxy_remote_dns()}
              labelHidden
              checked={remoteDnsOverSocks5}
              disabled={editingDisabled || saving}
              onchange={(checked) => {
                remoteDnsOverSocks5 = checked;
              }}
            />
          </SettingsRow>
        {/if}

        <div class="auth-section">
          <button
            type="button"
            class="auth-toggle"
            aria-expanded={authExpanded}
            onclick={() => {
              authExpanded = !authExpanded;
            }}
          >
            <span>{m.network_proxy_auth_toggle()}</span>
            {#if hasStoredPassword && !clearStoredPassword}
              <Badge tone="success" dot>{m.network_proxy_password_saved()}</Badge>
            {/if}
          </button>

          {#if authExpanded}
            <div class="auth-fields">
              <Field
                label={m.network_proxy_username()}
                autocomplete="off"
                spellcheck={false}
                bind:value={proxyUsername}
                disabled={editingDisabled || saving}
              />
              <Field
                label={m.network_proxy_password()}
                type="password"
                autocomplete="new-password"
                placeholder={hasStoredPassword && !clearStoredPassword
                  ? m.network_proxy_password_keep()
                  : ""}
                bind:value={proxyPassword}
                disabled={editingDisabled || saving}
                oninput={() => {
                  if (proxyPassword.length > 0) clearStoredPassword = false;
                }}
              />
              {#if hasStoredPassword && !clearStoredPassword}
                <div class="auth-clear">
                  <Button
                    variant="ghost"
                    disabled={editingDisabled || saving}
                    onclick={() => {
                      clearStoredPassword = true;
                      proxyPassword = "";
                    }}
                  >
                    {m.network_proxy_password_clear()}
                  </Button>
                </div>
              {/if}
            </div>
          {/if}
        </div>
      {/if}

      {#if proxyMode === "pac_url"}
        <SettingsRow
          settingId="network.proxy.pac"
          title={m.network_proxy_pac_url()}
          description={m.network_proxy_pac_help()}
        >
          <Field
            label={m.network_proxy_pac_url()}
            labelHidden
            placeholder="https://corp.example.com/proxy.pac"
            maxlength={1024}
            autocomplete="off"
            spellcheck={false}
            bind:value={pacUrl}
            disabled={editingDisabled || saving}
          />
        </SettingsRow>
      {/if}

      <div class="probe-row">
        <Button
          pending={testingProxy}
          disabled={loading || testingProxy}
          onclick={() => void runProxyTest()}
        >
          {m.network_test_proxy()}
        </Button>
        {#if proxyTestResult}
          <span
            class="probe-result"
            data-ok={proxyTestResult.ok}
            role={proxyTestResult.ok ? "status" : "alert"}
          >
            {testMessage(proxyTestResult)}
          </span>
        {/if}
      </div>
    </SettingsGroup>

    <div class="save-bar" data-dirty={isDirty}>
      <span class="save-bar-status" role="status">
        {#if isDirty}
          {m.network_bar_dirty()}
        {:else if pendingRestart}
          {m.network_bar_restart()}
        {:else}
          {m.network_bar_clean()}
        {/if}
      </span>
      <div class="save-bar-actions">
        {#if pendingRestart && !isDirty}
          <Button variant="primary" onclick={() => void restartBrowser()}>
            {m.network_restart_now()}
          </Button>
        {/if}
        <Button variant="ghost" disabled={!isDirty || saving} onclick={discardChanges}>
          {m.network_discard_action()}
        </Button>
        <Button
          type="submit"
          variant="primary"
          pending={saving}
          disabled={loading || saving || !isDirty}
        >
          {m.network_save_action()}
        </Button>
      </div>
    </div>
  </form>

  {#if toast}
    <Toast
      message={toast.message}
      tone={toast.tone}
      duration={toast.duration}
      closeLabel={m.network_dismiss()}
      actionLabel={toast.restart ? m.network_restart_now() : undefined}
      onaction={toast.restart ? () => void restartBrowser() : undefined}
      onclose={() => (toast = null)}
    />
  {/if}
</div>

<style>
  .network-page {
    display: grid;
    gap: 16px;
  }

  .scope-bar {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: space-between;
    gap: 10px;
  }

  .status-banner {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    padding: 12px 14px;
    border-radius: var(--radius-card);
    background: var(--color-card);
    box-shadow: var(--shadow-card);
  }

  .status-copy {
    display: grid;
    gap: 4px;
    min-width: 0;
  }

  .status-line {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 8px;
  }

  .status-summary {
    font-size: var(--text-body);
    font-weight: 500;
    color: var(--color-text);
  }

  .scope-guard {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: space-between;
    gap: 10px;
    padding: 10px 14px;
    border-radius: var(--radius-card);
    background: var(--color-fill);
    font-size: var(--text-label);
    color: var(--color-text);
  }

  .scope-guard-actions {
    display: flex;
    gap: 8px;
  }

  .status-actions {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 8px;
  }

  .network-form {
    display: grid;
    gap: 16px;
  }

  .preset-section {
    display: grid;
    gap: 10px;
    padding: 10px 14px;
  }

  .dns-summary {
    display: flex;
    align-items: center;
    gap: 12px;
    padding: 10px 14px;
    border-top: 1px solid var(--color-border);
  }

  .dns-summary-text {
    display: grid;
    flex: 1;
    gap: 1px;
    min-width: 0;
  }

  .dns-summary-title {
    font-size: var(--text-body);
    font-weight: 600;
    color: var(--color-text);
  }

  .dns-summary-sub {
    overflow: hidden;
    font-size: var(--text-caption);
    color: var(--color-muted);
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .dns-summary-tags {
    display: inline-flex;
    flex-shrink: 0;
    gap: 4px;
  }

  .tag-filters {
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
  }

  .preset-list {
    display: grid;
    gap: 2px;
    max-height: 240px;
    padding: 4px;
    overflow-y: auto;
    border-radius: var(--radius-card);
    background: var(--color-fill);
    overscroll-behavior: contain;
    scrollbar-width: thin;
  }

  .preset-list:focus-visible {
    outline: 2px solid var(--color-ring);
    outline-offset: 2px;
  }

  .preset-row {
    display: grid;
    grid-template-columns: 18px 28px minmax(0, 1fr) auto 84px;
    align-items: center;
    gap: 10px;
    box-sizing: border-box;
    min-height: 44px;
    padding: 6px 10px;
    border: 0;
    border-radius: var(--radius-row);
    background: transparent;
    color: var(--color-text);
    text-align: start;
    cursor: default;
    transition: background-color var(--motion-instant) var(--ease-smooth);
  }

  .preset-row:focus-visible {
    outline: 2px solid var(--color-ring);
    outline-offset: -2px;
  }

  .preset-row:disabled {
    opacity: 0.5;
  }

  .preset-row:hover:not(:disabled) {
    background: var(--color-fill-hover);
  }

  .preset-row[aria-checked="true"] {
    background: var(--row-active);
    box-shadow: var(--row-rim);
  }

  .indicator {
    display: grid;
    place-items: center;
    width: 16px;
    height: 16px;
    border-radius: var(--radius-capsule);
    box-shadow: inset 0 0 0 1.5px var(--color-border);
    color: var(--color-text);
  }

  .preset-row[aria-checked="true"] .indicator {
    box-shadow: inset 0 0 0 1.5px var(--color-text);
  }

  .preset-text {
    display: grid;
    min-width: 0;
  }

  .preset-name {
    overflow: hidden;
    font-size: var(--text-body);
    font-weight: 500;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .preset-summary {
    overflow: hidden;
    font-size: var(--text-caption);
    color: var(--color-muted);
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .preset-tags {
    display: inline-flex;
    flex-shrink: 0;
    gap: 4px;
    white-space: nowrap;
  }

  .preset-state {
    display: flex;
    justify-content: flex-end;
    white-space: nowrap;
  }

  .preset-empty {
    margin: 0;
    padding: 12px;
    font-size: var(--text-label);
    color: var(--color-muted);
  }

  @media (width <= 640px) {
    .preset-tags,
    .dns-summary-tags {
      display: none;
    }

    .preset-row {
      grid-template-columns: 18px 28px minmax(0, 1fr) auto;
    }
  }

  .host-port-row {
    display: grid;
    grid-template-columns: minmax(0, 1fr) 120px;
    gap: 10px;
    padding: 10px 14px;
  }

  .auth-section {
    display: grid;
    gap: 8px;
    padding: 8px 14px 12px;
    border-top: 1px solid var(--color-border);
  }

  .auth-toggle {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    padding: 4px 0;
    border: 0;
    background: transparent;
    color: var(--color-text);
    font: inherit;
    font-size: var(--text-body);
    font-weight: 500;
    cursor: default;
  }

  .auth-toggle:focus-visible {
    outline: 2px solid var(--color-ring);
    outline-offset: 2px;
  }

  .auth-fields {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(180px, 1fr));
    gap: 10px;
  }

  .auth-clear {
    grid-column: 1 / -1;
    display: flex;
    justify-content: flex-end;
  }

  .probe-row {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 10px;
    padding: 10px 14px;
    border-top: 1px solid var(--color-border);
  }

  .probe-result {
    font-size: var(--text-label);
    color: var(--color-danger);
  }

  .probe-result[data-ok="true"] {
    color: var(--color-success);
  }

  .probe-caption {
    margin: 0;
    padding: 0 14px 10px;
    font-size: var(--text-caption);
    color: var(--color-muted);
  }

  .save-bar {
    position: sticky;
    bottom: 0;
    z-index: 5;
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: space-between;
    gap: 10px;
    padding: 10px 14px;
    border-radius: var(--radius-card);
    background: var(--color-raised);
    box-shadow: var(--shadow-menu);
  }

  .save-bar-status {
    font-size: var(--text-label);
    color: var(--color-muted);
  }

  .save-bar[data-dirty="true"] .save-bar-status {
    color: var(--color-text);
    font-weight: 600;
  }

  .save-bar-actions {
    display: flex;
    flex-wrap: wrap;
    gap: 8px;
  }

  @media (prefers-reduced-motion: reduce) {
    .preset-row {
      transition: none;
    }
  }
</style>
