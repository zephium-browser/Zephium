<script lang="ts">
  import { onMount } from "svelte";
  import * as m from "$shared/i18n/messages";
  import { commands, type InstalledAgentV1, type WorkLocalServerV1 } from "$shared/ipc/bindings";
  import Mark from "$shared/ui/BrandMark";
  import chatgpt from "../../marks/chatgpt.svg";
  import chatgptDark from "../../marks/chatgpt-dark.svg";
  import claude from "../../marks/claude.svg";
  import type { Mind } from "../../lib/minds";
  import Models from "./Models.svelte";

  let {
    mind = $bindable(null),
    server = $bindable(null),
    discovering = $bindable(true),
    onsubmit,
  }: {
    mind?: Mind | null;
    server?: WorkLocalServerV1 | null;
    discovering?: boolean;
    onsubmit: () => void;
  } = $props();

  // Read from this computer only: which coding agents are already installed.
  let installed = $state<readonly InstalledAgentV1[] | null>(null);
  onMount(() => {
    let live = true;
    void Promise.resolve()
      .then(() => commands.agentsInstalled())
      .then((found) => {
        if (live) installed = found;
      })
      .catch(() => {
        if (live) installed = [];
      });
    return () => (live = false);
  });

  const coding = [
    { id: "codex", name: m.onb_agents_codex, mark: { light: chatgpt, dark: chatgptDark } },
    { id: "claude_code", name: m.onb_agents_claude, mark: { light: claude } },
  ] as const;
</script>

<div class="agents">
  <ul class="coding" role="list" aria-label={m.onb_agents_coding()}>
    {#each coding as agent, index (agent.id)}
      {@const found = installed?.includes(agent.id) ?? false}
      <li style:--i={index} data-found={found}>
        <Mark mark={agent.mark} size={20} />
        <span class="name">{agent.name()}</span>
        <span class="state"
          >{installed === null
            ? m.onb_agents_looking()
            : found
              ? m.onb_agents_found()
              : m.onb_agents_missing()}</span
        >
      </li>
    {/each}
  </ul>
  <Models bind:mind bind:server bind:discovering {onsubmit} />
</div>

<style>
  .agents {
    display: grid;
    justify-items: center;
    gap: 18px;
  }

  .coding {
    display: flex;
    gap: 10px;
    margin: 0;
    padding: 0;
    list-style: none;
  }

  .coding li {
    display: flex;
    align-items: center;
    gap: 10px;
    block-size: 40px;
    padding-inline: 12px 16px;
    border-radius: var(--radius-capsule);
    background: var(--color-card);
    box-shadow: var(--shadow-raise);
    animation: lift 620ms var(--ease-emphasized) backwards;
    animation-delay: calc(240ms + var(--i) * 50ms);
  }

  .coding li[data-found="false"] {
    opacity: 0.72;
  }

  .name {
    color: var(--color-text);
    font-size: 14px;
    font-weight: 500;
  }

  .state {
    color: var(--color-muted);
    font-size: 12.5px;
  }

  @keyframes lift {
    from {
      opacity: 0;
      translate: 0 10px;
    }
  }

  @media (prefers-reduced-motion: reduce) {
    .coding li {
      animation: none;
    }
  }
</style>
