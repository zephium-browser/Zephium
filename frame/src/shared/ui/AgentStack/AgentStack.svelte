<script lang="ts" module>
  import * as m from "$shared/i18n/messages";

  const providers = {
    claude_code: "anthropic",
    codex: "open_ai",
    gemini: "google",
    acp: "compatible",
  } as const;
  const names = {
    zephium: m.work_agent_zephium,
    claude_code: m.work_agent_claude,
    codex: m.work_agent_codex,
    gemini: m.work_agent_gemini,
    acp: m.desk_agent_acp,
  };
  type Agent = {
    id: string;
    agent: keyof typeof names;
    lit: boolean;
    asking: boolean;
    seed?: string;
  };
</script>

<script lang="ts">
  import ProviderMark from "$shared/ui/ProviderMark";
  import { Character, leadLook } from "$shared/ui/presence";

  let { agents }: { agents: readonly Agent[] } = $props();
</script>

{#if agents.length}
  <span class="stack" role="group" aria-label={m.desk_add_agents()}>
    {#each agents.slice(0, 3) as agent (agent.id)}
      {@const name = names[agent.agent]()}
      {@const label = agent.asking
        ? `${name}, ${m.desk_state_needs()}`
        : agent.lit
          ? `${name}, ${m.resource_new()}`
          : name}
      <span class="disc" class:asking={agent.asking} role="img" aria-label={label} title={label}>
        {#if agent.agent === "zephium"}
          <Character size={12} look={agent.seed ? leadLook(agent.seed) : undefined} />
        {:else}
          <ProviderMark provider={providers[agent.agent]} size={12} />
        {/if}
        {#if agent.lit}<span class="dot" aria-hidden="true"></span>{/if}
      </span>
    {/each}
    {#if agents.length > 3}<bdi class="more">+{agents.length - 3}</bdi>{/if}
  </span>
{/if}

<style>
  .stack {
    display: inline-flex;
    flex: none;
    align-items: center;
  }

  .disc {
    display: grid;
    position: relative;
    flex: none;
    place-items: center;
    inline-size: 20px;
    block-size: 20px;
    border-radius: var(--radius-capsule);
    background: var(--color-product-plate);
    box-shadow: 0 0 0 1.5px var(--stack-ring, var(--color-canvas));
    color: var(--color-product-ink);
  }

  .disc + .disc {
    margin-inline-start: -6px;
  }

  .asking {
    background: var(--color-state-needs-soft);
    color: var(--color-text);
  }

  .dot {
    position: absolute;
    inset-block-start: 0;
    inset-inline-end: 0;
    inline-size: 6px;
    block-size: 6px;
    border-radius: var(--radius-capsule);
    background: var(--color-state-running);
    z-index: 1;
  }

  .more {
    margin-inline-start: 4px;
    color: var(--color-muted);
    font-size: var(--text-caption);
  }

  @media (forced-colors: active) {
    .disc {
      outline: 1px solid CanvasText;
    }

    .asking {
      outline-style: dashed;
    }

    .dot {
      background: Highlight;
      forced-color-adjust: none;
    }
  }
</style>
