<script lang="ts">
  import { untrack } from "svelte";
  import * as m from "$shared/i18n/messages";
  import { ControlSettingsSession } from "$domain/control";
  import Button from "$shared/ui/Button";
  import Icon from "$shared/ui/Icon";
  import SettingsGroup from "$shared/ui/SettingsGroup";
  import SettingsRow from "$shared/ui/SettingsRow";
  import ComputerTerminal01Icon from "@hugeicons/core-free-icons/ComputerTerminal01Icon";
  import Plug01Icon from "@hugeicons/core-free-icons/Plug01Icon";
  import AiBrain01Icon from "@hugeicons/core-free-icons/AiBrain01Icon";
  import { actionTime, lastUsed, scopeSentence } from "../lib/labels";

  let {
    profile,
    cliAction,
  }: {
    profile: string;
    cliAction?: (install: boolean) => Promise<boolean>;
  } = $props();

  let session = $state.raw<ControlSettingsSession | null>(null);
  $effect(() => {
    const owner = new ControlSettingsSession(profile);
    session = owner;
    untrack(() => void owner.start());
    return () => owner.dispose();
  });

  let cliBusy = $state(false);
  let cliFailed = $state(false);
  let copied = $state<string | null>(null);
  let copyFailed = $state(false);
  let completionDetails = $state(false);
  const snapshot = $derived(session?.snapshot);
  const names = $derived(new Map(snapshot?.clients.map((client) => [client.id, client.name])));
  const timeFormat = new Intl.DateTimeFormat(undefined, { dateStyle: "short", timeStyle: "short" });
  const marks = { cli: ComputerTerminal01Icon, mcp: Plug01Icon, session: AiBrain01Icon };
  const browserActions: Readonly<Record<string, () => string>> = {
    "browser.session": m.control_browser_session,
    "browser.tab": m.control_browser_audit_tab,
    "browser.navigate": m.control_browser_audit_open,
    "browser.snapshot": m.control_browser_audit_snapshot,
    "browser.read": m.control_browser_audit_read,
    "browser.act": m.control_browser_audit_interact,
    "browser.wait": m.control_browser_audit_wait,
    "browser.screenshot": m.control_browser_audit_capture,
    "browser.download": m.control_browser_audit_download,
  };

  const completions = $derived.by<[string, string][]>(() => {
    if (!snapshot || !completionDetails) return [];
    const command = snapshot.cli_command;
    return [
      ["Bash", `source <(${command} completions bash)`],
      ["Zsh", `source <(${command} completions zsh)`],
      ["Fish", `${command} completions fish | source`],
      ["PowerShell", `${command} completions powershell | Out-String | Invoke-Expression`],
    ];
  });

  async function cli(install: boolean) {
    if (!cliAction || cliBusy) return;
    cliBusy = true;
    cliFailed = false;
    try {
      cliFailed = !(await cliAction(install));
      if (!cliFailed) await session?.refresh();
    } catch {
      cliFailed = true;
    } finally {
      cliBusy = false;
    }
  }

  async function copy(shell: string, line: string) {
    copyFailed = false;
    copied = null;
    try {
      await navigator.clipboard.writeText(line);
      copied = shell;
    } catch {
      copyFailed = true;
    }
  }

  function browserAccess(event: Event) {
    const input = event.currentTarget as HTMLInputElement;
    const next = input.checked;
    input.checked = snapshot?.cli.browser_access ?? false;
    void session?.setBrowserAccess(next);
  }
</script>

<SettingsGroup title={m.control_command_line()}>
  {#if snapshot}
    <SettingsRow
      title={m.control_installation()}
      description={snapshot.cli.version
        ? m.control_cli_version({
            version: snapshot.cli.version,
            status: snapshot.cli.installed ? m.control_installed() : m.control_not_installed(),
          })
        : m.control_cli_unavailable()}
    >
      <Button
        disabled={!cliAction}
        pending={cliBusy}
        onclick={() => void cli(!snapshot.cli.installed)}
      >
        {snapshot.cli.installed ? m.control_remove() : m.control_install()}
      </Button>
    </SettingsRow>
    <SettingsRow title={m.control_cli_browser()}>
      <input
        type="checkbox"
        role="switch"
        aria-label={m.control_cli_browser()}
        checked={snapshot.cli.browser_access}
        disabled={!!session?.busy}
        onchange={browserAccess}
      />
    </SettingsRow>
    <SettingsRow title={m.control_completions()}>
      <Button
        aria-expanded={completionDetails}
        onclick={() => (completionDetails = !completionDetails)}
      >
        {completionDetails ? m.control_hide_commands() : m.control_show_commands()}
      </Button>
    </SettingsRow>
    {#if completionDetails}
      <ul class="completions">
        {#each completions as [shell, line] (shell)}
          <li>
            <p><strong>{shell}</strong><code>{line}</code></p>
            <Button
              aria-label={m.control_copy_shell({ shell })}
              onclick={() => void copy(shell, line)}
            >
              {copied === shell ? m.control_copied() : m.control_copy()}
            </Button>
          </li>
        {/each}
      </ul>
      {#if copyFailed}<p class="feedback error" role="alert">{m.control_copy_failed()}</p>{/if}
    {/if}
  {:else if session?.failed}
    <p class="feedback error" role="alert">{m.control_settings_failed()}</p>
  {:else}
    <p class="feedback" role="status">{m.control_loading()}</p>
  {/if}
  {#if snapshot && (cliFailed || session?.failed)}
    <p class="feedback error" role="alert">{m.control_change_failed()}</p>
  {/if}
</SettingsGroup>

{#if snapshot}
  {#if snapshot.browser}
    {@const browser = snapshot.browser}
    <SettingsGroup title={m.control_browser_session()}>
      <SettingsRow
        title={browser.client}
        description={browser.paused
          ? m.control_browser_paused()
          : browser.signed_in
            ? m.control_browser_space_read({
                origin: browser.signed_in.origin,
                space: browser.signed_in.name,
              })
            : m.control_browser_session_owner()}
      >
        <Button
          disabled={!!session?.busy || browser.stopping}
          pending={browser.stopping}
          onclick={() => void session?.stopBrowser(browser.id)}
        >
          {browser.stopping
            ? m.control_browser_stopping()
            : browser.signed_in
              ? m.control_browser_revoke()
              : m.control_browser_stop()}
        </Button>
      </SettingsRow>
      {#each browser.tabs as tab (tab.id)}
        <SettingsRow title={tab.host ?? m.control_browser_blank_tab()}>
          <span class="controlled">{m.control_browser_controlled()}</span>
        </SettingsRow>
      {/each}
    </SettingsGroup>
  {/if}
  <SettingsGroup title={m.control_connected()}>
    {#each snapshot.clients as client (client.id)}
      <div class="client">
        <span class="mark" aria-hidden="true"><Icon icon={marks[client.kind]} size={18} /></span>
        <div class="client-copy">
          <h3><bdi>{client.name}</bdi></h3>
          <p>{scopeSentence(client.scopes)}</p>
          <p class="usage">
            {#if client.connected}{m.control_live()} ·
            {/if}
            {lastUsed(client.last_used)}
          </p>
        </div>
        <Button
          disabled={!!session?.busy}
          aria-label={m.control_revoke_client({ name: client.name })}
          onclick={() => void session?.revoke(client.id)}>{m.control_revoke()}</Button
        >
      </div>
    {:else}
      <p class="feedback">{m.control_no_clients()}</p>
    {/each}
  </SettingsGroup>

  <SettingsGroup title={m.control_recent_actions()}>
    {#if snapshot.recent_actions.length}
      <ol class="audit">
        {#each snapshot.recent_actions as row, index (index)}
          {@const at = actionTime(row.at)}
          <li>
            <div>
              <bdi>{names.get(row.client) ?? row.client}</bdi>
              {#if browserActions[row.action]}
                <span>{browserActions[row.action]?.()}</span>
              {:else}
                <code>{row.action}</code>
              {/if}
            </div>
            <div class="audit-right">
              <span>{row.outcome === "ok" ? m.control_action_ok() : row.outcome}</span>
              {#if at}<time datetime={at.toISOString()}>{timeFormat.format(at)}</time>{/if}
            </div>
          </li>
        {/each}
      </ol>
    {:else}
      <p class="feedback">{m.control_no_actions()}</p>
    {/if}
  </SettingsGroup>
{/if}

<style>
  input {
    accent-color: var(--color-lit);
  }

  .feedback {
    margin: 0;
    padding: 14px 18px;
    color: var(--color-muted);
    font-size: var(--text-label);
  }

  .error {
    color: var(--color-danger);
  }

  .client,
  .audit li,
  .completions li {
    display: flex;
    align-items: center;
    gap: 12px;
    min-inline-size: 0;
    padding: 12px 18px;
  }

  .client-copy,
  .completions p {
    flex: 1;
    min-inline-size: 0;
  }

  .client h3,
  .client p,
  .completions p {
    margin: 0;
    overflow-wrap: anywhere;
  }

  .client h3 {
    color: var(--color-text);
    font-size: var(--text-page-title);
    font-weight: 550;
  }

  .client p,
  .audit li,
  .completions li {
    color: var(--color-muted);
    font-size: var(--text-label);
  }

  .mark {
    display: grid;
    flex: none;
    inline-size: 32px;
    block-size: 32px;
    border-radius: var(--radius-control);
    background: var(--color-fill);
    color: var(--color-text);
    place-items: center;
  }

  .usage {
    display: flex;
    align-items: center;
    gap: 5px;
    padding-block-start: 3px;
  }

  .controlled {
    color: var(--color-muted);
    font-size: var(--text-label);
  }

  .audit,
  .completions {
    margin: 0;
    padding: 0;
    list-style: none;
  }

  .audit li {
    justify-content: space-between;
  }

  .audit li > div,
  .completions p {
    display: grid;
    gap: 3px;
    overflow-wrap: anywhere;
  }

  .audit-right {
    text-align: end;
  }

  .client + .client,
  .audit li + li,
  .completions li + li {
    border-block-start: 1px solid var(--color-border);
  }
</style>
