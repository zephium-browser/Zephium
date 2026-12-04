<script lang="ts">
  import { onMount } from "svelte";
  import Icon from "$shared/ui/Icon";
  import ListRow from "$shared/ui/ListRow";
  import ProviderMark from "$shared/ui/ProviderMark";
  import * as m from "$shared/i18n/messages";
  import type { SessionAgent } from "$domain/sessions";
  import { agentProvider } from "../../lib/desk-agents";
  import { ArrowReloadHorizontalIcon } from "../../lib/icons";

  export type Coder = { agent: SessionAgent; name: string; install: string };
  let {
    coders,
    installed,
    onstart,
    onattach,
  }: {
    coders: readonly Coder[];
    /** Which are on this computer; null while that is still being read. */
    installed: ReadonlySet<SessionAgent> | null;
    onstart: (agent: SessionAgent) => void;
    /** Brings a session already running on this computer onto the desk. */
    onattach?: () => void;
  } = $props();
  /** The missing agent whose install line is open. */
  let opened = $state<SessionAgent | null>(null);
  let list = $state<HTMLElement>();
  onMount(() => list?.querySelector<HTMLButtonElement>("button")?.focus({ preventScroll: true }));
  function keys(event: KeyboardEvent) {
    if (event.key !== "ArrowDown" && event.key !== "ArrowUp") return;
    const rows = [...(list?.querySelectorAll<HTMLButtonElement>("button") ?? [])];
    const at = rows.indexOf(document.activeElement as HTMLButtonElement);
    event.preventDefault();
    const step = event.key === "ArrowDown" ? 1 : -1;
    rows[(at + step + rows.length) % rows.length]?.focus();
  }
</script>

<!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
<ul class="agents" aria-label={m.desk_island_agents()} bind:this={list} onkeydown={keys}>
  {#each coders as coder (coder.agent)}
    {@const provider = agentProvider(coder.agent)}
    {@const ready = !!installed?.has(coder.agent)}
    <li>
      <ListRow
        label={coder.name}
        description={installed === null
          ? undefined
          : ready
            ? m.desk_island_agent_ready()
            : m.desk_island_agent_missing()}
        aria-expanded={ready ? undefined : opened === coder.agent}
        disabled={installed === null}
        onclick={() => {
          if (ready) onstart(coder.agent);
          else opened = opened === coder.agent ? null : coder.agent;
        }}
      >
        {#snippet leading()}<span class="mark" data-absent={!ready || undefined}
            >{#if provider}<ProviderMark {provider} size={18} />{/if}</span
          >{/snippet}
      </ListRow>
      {#if !ready && opened === coder.agent}
        <div class="how-to">
          <p>{m.desk_island_install()}</p>
          <code>{coder.install}</code>
        </div>
      {/if}
    </li>
  {/each}
  {#if onattach}
    <li class="rule" role="separator"></li>
    <li>
      <ListRow label={m.desk_island_attach()} onclick={onattach}>
        {#snippet leading()}<span class="mark"
            ><Icon icon={ArrowReloadHorizontalIcon} size={16} strokeWidth={1.6} /></span
          >{/snippet}
      </ListRow>
    </li>
  {/if}
</ul>

<style>
  .agents {
    display: grid;
    gap: 1px;
    min-inline-size: 0;
    margin: 0;
    padding: 0;
    list-style: none;
  }

  .mark {
    display: grid;
    place-items: center;
    inline-size: 28px;
    block-size: 28px;
    border-radius: var(--radius-control-compact);
    background: var(--color-fill);
    color: var(--color-text);
  }

  .mark[data-absent] {
    opacity: 0.5;
    filter: grayscale(1);
  }

  .how-to {
    display: grid;
    gap: 8px;
    margin: 2px 8px 8px;
  }

  .how-to p {
    margin: 0;
    color: var(--color-muted);
    font-size: var(--text-label);
    line-height: 17px;
  }

  code {
    padding: 6px 8px;
    border-radius: var(--radius-inset);
    background: var(--color-fill);
    color: var(--color-text);
    font-family: var(--font-mono);
    font-size: var(--text-caption);
    overflow-wrap: anywhere;
    user-select: all;
  }

  .rule {
    block-size: 1px;
    margin: 4px 8px;
    background: var(--color-border);
  }

  @media (forced-colors: active) {
    .mark {
      border: 1px solid CanvasText;
    }
  }
</style>
