<script lang="ts">
  import * as m from "$shared/i18n/messages";
  import ZephiumTile from "$shared/ui/ZephiumTile";
  import type { DeskAgents } from "$domain/desk-agents";
  import AgentBadge from "./AgentBadge.svelte";

  let {
    agents,
    rail = false,
    onopen,
  }: { agents: DeskAgents; rail?: boolean; onopen: () => void } = $props();
  const away = $derived(agents.elsewhere);
  const waiting = $derived(away.some((one) => one.waiting > 0));
  const said = $derived(
    away.length > 1
      ? m.agent_elsewhere_some({ count: away.length })
      : away[0] && away[0].waiting > 0
        ? m.agent_elsewhere_waiting({ name: away[0].name })
        : m.agent_elsewhere({ name: away[0]?.name ?? "" }),
  );
</script>

<!-- The agent at work on another desk of this Space: one quiet line, only while it is. -->
{#if away.length}{#if rail}<AgentBadge at="head" title={said} />{:else}<button
      type="button"
      class="away"
      data-waiting={waiting}
      onclick={onopen}><ZephiumTile size={12} /><span>{said}</span></button
    >{/if}{/if}

<style>
  .away {
    display: flex;
    align-items: center;
    gap: 7px;
    inline-size: 100%;
    min-inline-size: 0;
    block-size: 24px;
    padding-inline: 11px 8px;
    border: 0;
    border-radius: var(--radius-row);
    background: transparent;
    color: var(--color-muted);
    font: inherit;
    font-size: var(--text-caption);
    text-align: start;
    cursor: default;
  }

  .away > span {
    overflow: hidden;
    min-inline-size: 0;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .away:hover {
    background: var(--color-fill);
    color: var(--color-text);
  }

  .away[data-waiting="true"] {
    color: var(--color-accent);
    font-weight: 600;
  }
</style>
