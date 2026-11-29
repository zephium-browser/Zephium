<script lang="ts">
  import * as m from "$shared/i18n/messages";
  import { Copy01Icon, GithubIcon, LinkSquare02Icon, Tick02Icon } from "@hugeicons/core-free-icons";
  import { commands, type WorkCliStatusV1 } from "$shared/ipc/bindings";
  import type { GithubSession } from "$domain/github";
  import Button from "$shared/ui/Button";
  import Icon from "$shared/ui/Icon";
  import {
    deviceSignInUnavailable,
    markDeviceSignInUnavailable,
  } from "../lib/github-device.svelte";
  import { PAUSED_WORDS, githubProblem } from "../lib/github-words";

  let {
    session,
    cli = null,
    compact = false,
    oncancel,
  }: {
    session: GithubSession;
    /** The GitHub CLI's state where the host knows it; null when it was not asked. */
    cli?: WorkCliStatusV1 | null;
    /** Inside an area's connections rather than on a Settings page. */
    compact?: boolean;
    /** Shown inline, the host can fold it away again. */
    oncancel?: () => void;
  } = $props();

  const CLI_PAGE = "https://cli.github.com/";
  let doing = $state<"device" | "import" | "disconnect" | "sync" | null>(null);
  let problem = $state<string | null>(null);
  let confirming = $state(false);
  let copied = $state(false);
  let synced = $state(false);
  let stopped = false;

  const status = $derived(session.status);
  const device = $derived(session.device);
  const unconfigured = $derived(deviceSignInUnavailable());
  const offerCli = $derived(cli !== "missing");

  // The code's remaining minutes, counted while it is shown.
  let now = $state(Date.now());
  $effect(() => {
    if (!device) return;
    now = Date.now();
    const timer = setInterval(() => (now = Date.now()), 15_000);
    return () => clearInterval(timer);
  });
  const minutes = $derived(device ? Math.max(0, Math.ceil((device.expiresAt - now) / 60_000)) : 0);

  async function signIn() {
    if (doing) return;
    problem = null;
    stopped = false;
    doing = "device";
    const done = await session.connect();
    doing = null;
    if (done.ok || stopped) return;
    if (done.error.kind === "not_configured") markDeviceSignInUnavailable();
    else problem = githubProblem(done.error, "device");
  }

  function stop() {
    stopped = true;
    session.cancel();
    doing = null;
  }

  async function useCli() {
    if (doing) return;
    problem = null;
    doing = "import";
    const done = await session.importGh();
    doing = null;
    if (!done.ok) problem = githubProblem(done.error, "import");
  }

  async function disconnect() {
    if (doing) return;
    problem = null;
    doing = "disconnect";
    const done = await session.disconnect();
    doing = null;
    confirming = false;
    if (!done.ok) problem = m.github_disconnect_failed();
  }

  async function sync() {
    if (doing) return;
    problem = null;
    synced = false;
    doing = "sync";
    const done = await session.refreshLinks(null);
    doing = null;
    // Asked for, not finished: the links say when they have caught up.
    if (done.ok) synced = true;
    else problem = githubProblem(done.error, "other");
  }

  async function copy(code: string) {
    try {
      await navigator.clipboard.writeText(code);
      copied = true;
      setTimeout(() => (copied = false), 1600);
    } catch {
      copied = false;
    }
  }

  const open = (url: string) => void commands.browserOpenUrl(url, true).catch(() => {});

  $effect(() => () => {
    if (doing === "device") session.cancel();
  });
</script>

<div class="github" data-compact={compact || undefined} aria-busy={!status && !session.error}>
  {#if device}
    <div class="code-block">
      <p class="label" id="github-code-label">{m.github_code_label()}</p>
      <div class="code-row">
        <output class="code" aria-labelledby="github-code-label">{device.code}</output>
        <Button size="compact" variant="secondary" onclick={() => void copy(device.code)}>
          <Icon icon={copied ? Tick02Icon : Copy01Icon} size={13} />
          {copied ? m.github_copied() : m.github_copy()}
        </Button>
      </div>
      <p class="body">{m.github_code_step()}</p>
      <div class="actions">
        <Button size="compact" variant="primary" onclick={() => open(device.uri)}>
          <Icon icon={LinkSquare02Icon} size={13} />
          {m.github_open_page()}
        </Button>
        <Button size="compact" variant="ghost" onclick={stop}>{m.github_cancel()}</Button>
      </div>
      <p class="waiting" role="status">
        <span class="pulse" aria-hidden="true"></span>
        <span
          >{m.github_waiting()}
          {minutes > 1
            ? m.github_expires({ minutes: String(minutes) })
            : m.github_expires_soon()}</span
        >
      </p>
    </div>
  {:else if !status}
    {#if session.error}
      <p class="problem" role="alert">{m.github_status_failed()}</p>
      <div class="actions">
        <Button size="compact" variant="secondary" onclick={() => void session.refresh()}
          >{m.area_try_again()}</Button
        >
      </div>
    {:else}
      <p class="body quiet">{m.github_checking()}</p>
    {/if}
  {:else if status.state === "connected"}
    <div class="account">
      <span class="mark" aria-hidden="true"><Icon icon={GithubIcon} size={18} /></span>
      <div class="account-text">
        <p class="title">
          {status.login
            ? m.github_connected_as({ login: status.login })
            : m.area_github_connected()}
        </p>
        <p class="body">{synced ? m.github_sync_asked() : m.github_connected_body()}</p>
      </div>
    </div>
    {#if confirming}
      <div class="confirm" role="alertdialog" aria-labelledby="github-disconnect-title">
        <p class="title" id="github-disconnect-title">{m.github_disconnect_title()}</p>
        <p class="body">{m.github_disconnect_body()}</p>
        <div class="actions">
          <Button size="compact" variant="secondary" onclick={() => (confirming = false)}
            >{m.github_cancel()}</Button
          >
          <Button
            size="compact"
            variant="danger"
            pending={doing === "disconnect"}
            onclick={() => void disconnect()}>{m.github_disconnect_confirm()}</Button
          >
        </div>
      </div>
    {:else}
      <div class="actions">
        <Button
          size="compact"
          variant="secondary"
          pending={doing === "sync"}
          onclick={() => void sync()}>{m.github_refresh()}</Button
        >
        <Button size="compact" variant="ghost" onclick={() => (confirming = true)}
          >{m.github_disconnect()}</Button
        >
      </div>
    {/if}
  {:else}
    {#if status.state === "paused"}
      <p class="title attention">{m.github_paused()}</p>
      <p class="body">{status.paused ? PAUSED_WORDS[status.paused]() : ""}</p>
    {:else if !compact}
      <p class="body">{m.github_about()}</p>
    {/if}
    {#if unconfigured}
      <p class="body note">
        {offerCli ? m.github_not_configured() : m.github_not_configured_no_cli()}
      </p>
    {/if}
    <div class="actions">
      {#if !unconfigured}
        <Button
          size="compact"
          variant="primary"
          pending={doing === "device"}
          disabled={doing !== null && doing !== "device"}
          onclick={() => void signIn()}
        >
          <Icon icon={GithubIcon} size={13} />
          {m.github_sign_in()}
        </Button>
      {/if}
      {#if offerCli}
        <Button
          size="compact"
          variant={unconfigured ? "primary" : "secondary"}
          pending={doing === "import"}
          disabled={doing !== null && doing !== "import"}
          onclick={() => void useCli()}>{m.github_use_cli()}</Button
        >
      {:else if unconfigured}
        <Button size="compact" variant="primary" onclick={() => open(CLI_PAGE)}
          >{m.github_get_cli()}</Button
        >
      {/if}
      {#if oncancel}<Button size="compact" variant="ghost" onclick={oncancel}
          >{m.github_cancel()}</Button
        >{/if}
    </div>
    {#if offerCli && cli === "signed_out"}<p class="body quiet">
        {m.github_cli_hint_signed_out()}
      </p>{:else if offerCli}<p class="body quiet">{m.github_cli_hint()}</p>{/if}
  {/if}
  {#if problem}<p class="problem" role="alert">{problem}</p>{/if}
</div>

<style>
  .github {
    display: flex;
    flex-direction: column;
    gap: 8px;
    min-width: 0;
    padding: 14px 18px 14px 16px;
  }

  .github[data-compact] {
    gap: 6px;
    padding: 0;
  }

  .title {
    color: var(--color-text);
    font-size: var(--text-body);
    font-weight: 550;
    line-height: 18px;
  }

  .attention {
    color: var(--color-warning);
  }

  .body,
  .label {
    color: var(--color-muted);
    font-size: var(--text-label);
    line-height: 16px;
  }

  .label {
    color: var(--color-faint);
    font-weight: 550;
  }

  .quiet {
    color: var(--color-faint);
  }

  .note {
    color: var(--color-label-secondary);
  }

  .problem {
    color: var(--color-danger);
    font-size: var(--text-label);
    line-height: 16px;
  }

  .actions {
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
    padding-block-start: 2px;
  }

  .account {
    display: flex;
    align-items: center;
    gap: 10px;
  }

  .mark {
    display: grid;
    flex: none;
    inline-size: 32px;
    block-size: 32px;
    border-radius: 50%;
    background: var(--row-active);
    color: var(--color-text);
    place-items: center;
  }

  .account-text {
    display: flex;
    flex-direction: column;
    gap: 1px;
    min-width: 0;
  }

  .code-block {
    display: flex;
    flex-direction: column;
    gap: 8px;
  }

  .code-row {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 8px;
  }

  /* The code is read off and typed in: large, spaced, and selectable whole. */
  .code {
    padding: 4px 10px;
    border-radius: var(--radius-inset);
    background: var(--row-active);
    color: var(--color-text);
    font-family: var(--font-mono);
    font-size: 18px;
    font-variant-numeric: tabular-nums;
    font-weight: 600;
    letter-spacing: 0.12em;
    user-select: all;
  }

  .waiting {
    display: flex;
    align-items: baseline;
    gap: 8px;
    color: var(--color-faint);
    font-size: var(--text-label);
    line-height: 16px;
  }

  .pulse {
    flex: none;
    inline-size: 6px;
    block-size: 6px;
    border-radius: 50%;
    background: var(--color-muted);
    animation: pulse 1.6s var(--ease-smooth) infinite;
  }

  .confirm {
    display: flex;
    flex-direction: column;
    gap: 6px;
    padding: 10px;
    border-radius: var(--radius-inset);
    background: color-mix(in oklab, var(--color-danger) 10%, transparent);
  }

  @keyframes pulse {
    50% {
      opacity: 0.25;
    }
  }

  @media (prefers-reduced-motion: reduce) {
    .pulse {
      animation: none;
    }
  }
</style>
