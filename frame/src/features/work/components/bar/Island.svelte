<script lang="ts">
  import type { Snippet } from "svelte";
  import * as m from "$shared/i18n/messages";

  let {
    tools,
    faces,
    status,
  }: {
    tools: Snippet;
    /** The agents' faces, after the tools. */
    faces?: Snippet;
    /** The run's line and what it opens: cells of the island, never a strip of their own. */
    status?: Snippet;
  } = $props();
</script>

<!-- One floating island at the canvas's foot. At rest it is the tools and the agents; a run widens
     it to the left with its line, and a question or the run's rows grow it upward. -->
<div class="island" data-island>
  {@render status?.()}
  <div class="tools" role="toolbar" aria-label={m.work_env_toolbar()}>
    {@render tools()}
  </div>
  {#if faces}<div class="agents">{@render faces()}</div>{/if}
</div>

<style>
  .island {
    position: relative;
    display: grid;
    grid-template-columns: minmax(0, max-content) max-content max-content;
    grid-template-areas:
      "expand expand expand"
      "ask ask ask"
      "line tools agents";
    align-items: center;
    box-sizing: border-box;
    max-inline-size: calc(100% - 32px);
    min-block-size: 44px;
    padding: 4px;
    border-radius: var(--radius-panel);
    background: var(--color-float);
    box-shadow: var(--shadow-float), var(--shine-top);
    color: var(--color-text);
    pointer-events: auto;
  }

  /* The line loads after the tools; nothing stands in for it meanwhile. */
  .island > :global(.load-state[role="status"]) {
    display: none;
  }

  .island > :global(.load-state[role="alert"]),
  .island > :global(.failure) {
    grid-column: 1 / -1;
  }

  .tools {
    grid-area: tools;
    display: flex;
    align-items: center;
    gap: 2px;
    padding-inline: 2px;
  }

  .agents {
    position: relative;
    grid-area: agents;
    display: flex;
    align-items: center;
    padding-inline-start: 7px;
  }

  .agents::before {
    position: absolute;
    inset-block: 10px;
    inset-inline-start: 2px;
    inline-size: 1px;
    background: var(--color-border);
    content: "";
  }

  @media (forced-colors: active) {
    .island {
      border: 1px solid ButtonText;
    }
  }
</style>
