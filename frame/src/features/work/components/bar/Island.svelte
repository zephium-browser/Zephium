<script lang="ts">
  import type { Snippet } from "svelte";
  import { deskIsland } from "$session/desk-island.svelte";
  import { voiceIslandShown } from "$session/voice-island.svelte";
  import * as m from "$shared/i18n/messages";
  import { agentLive } from "../../lib/agent-live.svelte";

  let {
    tools,
    status,
  }: {
    tools: Snippet;
    /** The run's line and what it opens: cells of the island, never a strip of their own. */
    status?: Snippet;
  } = $props();
  const tenant = $derived(deskIsland.tenant);
  /** Our agent at work, waiting on the person or just done: its line stands alone. */
  const working = $derived(
    !!status &&
      !!(agentLive.current?.working || agentLive.current?.waiting || agentLive.current?.told),
  );
  const told = $derived(!!status && !!agentLive.current?.told);
  let island = $state<HTMLElement>();
  // Any move on the desk puts a finished run's line away and gives the tools back.
  $effect(() => {
    if (!told) return;
    const rest = (event: Event) => {
      if (event.target instanceof Node && island?.contains(event.target)) return;
      agentLive.current?.rest?.();
    };
    const key = (event: KeyboardEvent) => {
      if (["Shift", "Control", "Alt", "Meta"].includes(event.key)) return;
      rest(event);
    };
    window.addEventListener("pointerdown", rest, true);
    window.addEventListener("wheel", rest, { capture: true, passive: true });
    window.addEventListener("keydown", key, true);
    return () => {
      window.removeEventListener("pointerdown", rest, true);
      window.removeEventListener("wheel", rest, { capture: true });
      window.removeEventListener("keydown", key, true);
    };
  });
</script>

<!-- One floating island at the desk's foot. At rest it is the tools; a run widens it to the left
     with its line, and the voice island or an agent at work takes the tools' place while it speaks. -->
<div
  bind:this={island}
  class="island"
  data-island
  data-held={tenant?.kind}
  data-working={working || undefined}
  data-told={told || undefined}
  data-aside={voiceIslandShown() || undefined}
  inert={voiceIslandShown()}
>
  {#if tenant}
    <div class="tenant" role="status" aria-label={tenant.label}>{@render tenant.content()}</div>
  {:else}
    {@render status?.()}
    <!-- Kept while the agent works, only out of sight: the zoom level lives in it. -->
    <div class="tools" role="toolbar" aria-label={m.work_env_toolbar()} hidden={working}>
      {@render tools()}
    </div>
  {/if}
</div>

<style>
  .island {
    position: relative;
    display: grid;
    grid-template-columns: minmax(0, max-content) max-content;
    grid-template-areas:
      "expand expand"
      "ask ask"
      "line tools";
    align-items: center;
    box-sizing: border-box;
    max-inline-size: calc(100% - 32px);
    min-block-size: 44px;
    padding: 4px;
    border-radius: var(--radius-panel);
    background: var(--color-float);
    box-shadow: var(--shadow-float);
    color: var(--color-text);
    pointer-events: auto;

    /* The voice island stands in the same place while you speak. */
    transition:
      opacity var(--motion-base) var(--ease-out),
      transform var(--motion-base) var(--ease-out);
  }

  .island[data-aside] {
    opacity: 0;
    transform: scale(0.96);
  }

  .island[data-working] {
    grid-template-columns: minmax(0, max-content);
    grid-template-areas:
      "expand"
      "ask"
      "line";
  }

  /* Alone, the line needs no rule between it and the tools. */
  .island[data-working] :global(.docked .line::after) {
    display: none;
  }

  .island[data-held] {
    grid-template-columns: minmax(0, max-content);
    grid-template-areas: "tenant";
  }

  .tenant {
    grid-area: tenant;
    display: flex;
    align-items: center;
    min-inline-size: 0;
    animation: island-in var(--motion-base) var(--ease-out);
  }

  /* The line loads after the tools; nothing stands in for it meanwhile. */
  .island > :global(.load-state[role="status"]) {
    display: none;
  }

  .island > :global(.load-state[role="alert"]),
  .island > :global(.failure) {
    grid-column: 1 / -1;
  }

  .tools[hidden] {
    display: none;
  }

  .tools {
    grid-area: tools;
    display: flex;
    align-items: center;
    gap: 2px;
    animation: island-in var(--motion-base) var(--ease-out);
  }

  /* Each tool's plate is round, set concentric in the island's own curve. */
  .tools :global(.bar-tool:not(.small)) {
    border-radius: var(--radius-capsule);
  }

  .tools :global(.segmented) {
    --seg-radius: var(--radius-capsule);
  }

  @keyframes island-in {
    from {
      opacity: 0;
      transform: scale(0.98);
    }
  }

  @keyframes island-fade {
    from {
      opacity: 0;
    }
  }

  :global(:root[data-reduce-motion="true"]) .tools,
  :global(:root[data-reduce-motion="true"]) .tenant {
    animation-name: island-fade;
  }

  @media (prefers-reduced-motion: reduce) {
    .tools,
    .tenant {
      animation-name: island-fade;
    }
  }

  @media (forced-colors: active) {
    .island {
      border: 1px solid ButtonText;
    }
  }
</style>
