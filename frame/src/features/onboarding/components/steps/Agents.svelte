<script lang="ts">
  import { onDestroy } from "svelte";
  import { CommandLineIcon, Tick02Icon } from "@hugeicons/core-free-icons";
  import { commands, type CliPathStatus, type InstalledAgentV1 } from "$shared/ipc/bindings";
  import * as m from "$shared/i18n/messages";
  import { IS_WINDOWS } from "$shared/platform";
  import Button from "$shared/ui/Button";
  import Icon from "$shared/ui/Icon";
  import ProviderMark from "$shared/ui/ProviderMark";
  import { marks, names } from "../../lib/agents";

  let {
    agents,
    chosen,
    onchoose,
    install,
    oninstall,
  }: {
    agents: readonly InstalledAgentV1[];
    chosen: InstalledAgentV1 | null;
    onchoose: (agent: InstalledAgentV1 | null) => void;
    install: CliPathStatus | "conflict" | "failed" | "pending" | null;
    oninstall: (status: CliPathStatus | "conflict" | "failed" | "pending") => void;
  } = $props();

  const installed = $derived(typeof install === "object" && install?.installed ? install : null);
  const setup = $derived(installed && !installed.on_path ? installed.shell_setup : null);
  const line = $derived(
    setup?.[setup.shell === "fish" || setup.shell === "bash" ? setup.shell : "zsh"],
  );
  const detail = $derived.by(() => {
    if (install === "conflict") return m.onb_cli_conflict();
    if (install === "failed") return m.onb_cli_failed();
    if (setup) return m.onb_cli_shell();
    if (installed && IS_WINDOWS) return m.onb_cli_windows();
    if (installed?.on_path && installed.path) {
      return m.onb_cli_where({
        folder: installed.path.slice(0, installed.path.lastIndexOf("/")) || "/",
      });
    }
    return m.onb_cli_body();
  });
  let copyState = $state<"idle" | "copied" | "failed">("idle");
  let copyTimer: ReturnType<typeof setTimeout> | undefined;
  let destroyed = false;

  async function installCli() {
    if (install === "pending") return;
    oninstall("pending");
    const result = await commands.controlCliInstall().catch(() => null);
    if (result?.status === "ok" && result.data.installed) oninstall(result.data);
    else
      oninstall(result?.status === "error" && result.error === "conflict" ? "conflict" : "failed");
  }

  async function copy() {
    if (!line) return;
    clearTimeout(copyTimer);
    try {
      await navigator.clipboard.writeText(line);
      if (destroyed) return;
      copyState = "copied";
      copyTimer = setTimeout(() => (copyState = "idle"), 1500);
    } catch {
      if (!destroyed) copyState = "failed";
    }
  }

  onDestroy(() => {
    destroyed = true;
    clearTimeout(copyTimer);
  });
</script>

<div class="agents">
  {#each agents as agent (agent)}
    <div class="row">
      <span class="disc product"><ProviderMark provider={marks[agent]} size={18} /></span>
      <div class="copy"><strong>{names[agent]()}</strong><span>{m.onb_agents_found()}</span></div>
      <Button
        variant="secondary"
        size="compact"
        aria-pressed={agent === chosen}
        onclick={() => onchoose(agent === chosen ? null : agent)}
      >
        {#if agent === chosen}<Icon icon={Tick02Icon} size={14} />{m.onb_agents_starts()}
        {:else}{m.onb_agents_start()}{/if}
      </Button>
    </div>
  {/each}
  <p class="more">{m.onb_agents_more()}</p>
  <div class="row cli">
    <span class="disc"><Icon icon={CommandLineIcon} size={18} /></span>
    <div class="copy">
      <strong>{m.onb_cli_title()}</strong>
      <span class:error={install === "conflict" || install === "failed"} aria-live="polite"
        >{detail}</span
      >
    </div>
    {#if installed}
      <span class="done"><Icon icon={Tick02Icon} size={16} />{m.onb_cli_installed()}</span>
    {:else if install !== "conflict"}
      <Button
        variant="secondary"
        size="compact"
        pending={install === "pending"}
        onclick={installCli}
      >
        {m.onb_cli_install()}
      </Button>
    {/if}
  </div>
  {#if line}
    <div class="shell">
      <code>{line}</code>
      <Button variant="ghost" size="compact" onclick={copy}>
        {copyState === "copied" ? m.onb_cli_copied() : m.onb_cli_copy()}
      </Button>
    </div>
    {#if copyState === "failed"}<p class="error" role="alert">{m.onb_cli_copy_failed()}</p>{/if}
  {/if}
</div>

<style>
  .agents {
    inline-size: 520px;
  }

  .row {
    display: flex;
    align-items: center;
    gap: 10px;
    min-block-size: 60px;
  }

  .row + .row {
    border-block-start: 1px solid var(--color-border);
  }

  .disc {
    display: grid;
    flex: none;
    place-items: center;
    inline-size: 32px;
    block-size: 32px;
    border-radius: var(--radius-capsule);
    background: var(--color-fill);
  }

  .product {
    background: var(--color-product-plate);
  }

  .copy {
    display: grid;
    flex: 1;
  }

  strong {
    font-size: 15px;
    font-weight: 600;
    line-height: 20px;
  }

  .copy span,
  .more,
  .done,
  .error {
    color: var(--color-muted);
    font-size: 13px;
    line-height: 18px;
  }

  .more {
    margin: 6px 0 0 42px;
    color: var(--color-faint);
  }

  .cli {
    margin-block-start: 24px;
  }

  .done {
    display: flex;
    align-items: center;
    gap: 5px;
    color: var(--color-text);
    font-weight: 600;
  }

  .done :global(svg) {
    color: var(--color-success);
  }

  .copy span.error,
  .error {
    color: var(--color-danger);
  }

  .shell {
    display: flex;
    align-items: center;
    justify-content: space-between;
    margin-inline-start: 42px;
    padding: 8px 10px;
    border-radius: var(--radius-row);
    background: var(--color-tile);
  }

  code {
    font-family: var(--font-mono);
    font-size: 12px;
  }
</style>
