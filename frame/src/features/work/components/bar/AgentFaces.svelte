<script lang="ts">
  import { Popover } from "bits-ui";
  import ProviderMark from "$shared/ui/ProviderMark";
  import { Character, type Mood } from "$shared/ui/presence";
  import * as m from "$shared/i18n/messages";

  let {
    mood = "rest",
    onzephium,
  }: {
    /** Zephium's own agent as the run in view shows it. */
    mood?: Mood;
    onzephium?: () => void;
  } = $props();
  /** Agents the desk will run; until it does, each says so and starts nothing. */
  const PLANNED = [
    { id: "claude", provider: "anthropic", name: m.work_agent_claude },
    { id: "codex", provider: "open_ai", name: m.work_agent_codex },
    { id: "gemini", provider: "google", name: m.work_agent_gemini },
  ] as const;
  let open = $state<string | null>(null);
  let host = $state<HTMLElement>();
</script>

<div class="faces" role="group" aria-label={m.work_agents()} bind:this={host}>
  <button
    type="button"
    class="face"
    aria-pressed="true"
    aria-label={m.work_agent_zephium()}
    title={`${m.work_agent_zephium()} · ${m.work_agent_zephium_hint()}`}
    onclick={() => onzephium?.()}
  >
    <Character kind="lead" {mood} size={22} />
  </button>
  {#each PLANNED as agent (agent.id)}
    <Popover.Root
      open={open === agent.id}
      onOpenChange={(next) => (open = next ? agent.id : open === agent.id ? null : open)}
    >
      <Popover.Trigger>
        {#snippet child({ props })}<button
            {...props}
            type="button"
            class="face planned"
            aria-label={`${agent.name()} · ${m.work_agent_not_connected()}`}
          >
            <ProviderMark provider={agent.provider} size={17} />
          </button>{/snippet}
      </Popover.Trigger>
      <Popover.Content
        class="work-popover agent-soon"
        side="top"
        align="center"
        customAnchor={host?.closest<HTMLElement>("[data-island]") ?? undefined}
        sideOffset={10}
        collisionPadding={12}
        preventScroll={false}
        role="dialog"
        aria-label={agent.name()}
      >
        <div class="soon-head">
          <span class="soon-mark"><ProviderMark provider={agent.provider} size={20} /></span>
          <span class="soon-title">
            <span class="soon-name">{agent.name()}</span>
            <span class="soon-state">{m.work_agent_not_connected()}</span>
          </span>
        </div>
        <p class="soon-body">{m.work_agent_soon({ name: agent.name() })}</p>
      </Popover.Content>
    </Popover.Root>
  {/each}
</div>

<style>
  .faces {
    display: flex;
    align-items: center;
    gap: 2px;
  }

  .face {
    position: relative;
    display: grid;
    place-items: center;
    flex: none;
    inline-size: 34px;
    block-size: 34px;
    padding: 0;
    border: 0;
    border-radius: var(--radius-capsule);
    background: transparent;
    color: var(--color-label-secondary);
    cursor: default;
    transition:
      background-color var(--motion-fast) var(--ease-out),
      opacity var(--motion-fast) var(--ease-out),
      scale var(--motion-base) var(--ease-spring);
  }

  .face:focus-visible {
    outline: 2px solid var(--color-ring);
    outline-offset: -2px;
  }

  .face:hover,
  .face[data-state="open"] {
    background: var(--color-fill-hover);
  }

  .face:active {
    scale: 0.92;
    transition-duration: var(--motion-instant);
  }

  /* The field's agent: a ring, the way a picked tool shows pressed. */
  .face[aria-pressed="true"]::after {
    position: absolute;
    inset: 3px;
    border-radius: inherit;
    box-shadow: inset 0 0 0 1.5px var(--color-border-strong);
    content: "";
    pointer-events: none;
  }

  /* Not connected: the mark is there, quieter, until it can run. */
  .planned > :global(svg) {
    opacity: 0.5;
    filter: grayscale(0.6);
    transition:
      opacity var(--motion-fast) var(--ease-out),
      filter var(--motion-fast) var(--ease-out);
  }

  .planned:hover > :global(svg),
  .planned[data-state="open"] > :global(svg) {
    opacity: 1;
    filter: none;
  }

  :global(.work-popover.agent-soon) {
    inline-size: min(300px, calc(100vw - 24px));
    padding: 12px 14px;
  }

  .soon-head {
    display: flex;
    align-items: center;
    gap: 10px;
  }

  .soon-mark {
    display: grid;
    flex: none;
    place-items: center;
    inline-size: 32px;
    block-size: 32px;
    border-radius: var(--radius-control);
    background: var(--color-fill);
  }

  .soon-title {
    display: flex;
    flex-direction: column;
    gap: 1px;
    min-inline-size: 0;
  }

  .soon-name {
    font-weight: 600;
  }

  .soon-state {
    color: var(--color-muted);
    font-size: var(--text-label);
  }

  .soon-body {
    margin: 10px 0 0;
    color: var(--color-muted);
    font-size: var(--text-label);
    line-height: 1.45;
  }

  @media (prefers-reduced-motion: reduce) {
    .face:active {
      scale: 1;
    }
  }

  @media (forced-colors: active) {
    .face[aria-pressed="true"]::after {
      box-shadow: inset 0 0 0 1.5px ButtonText;
    }
  }
</style>
