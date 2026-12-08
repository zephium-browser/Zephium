<script lang="ts">
  import type { Snippet } from "svelte";
  import type { AgentProviderLabelV1, AgentStateV1 } from "$shared/ipc/bindings";
  import ProviderMark from "$shared/ui/ProviderMark";
  import { Shimmer } from "$shared/ui/presence";
  import { providerMark, stateLabel } from "../lib/words";

  let {
    provider,
    title,
    state,
    stateText,
    ontitle,
    editing,
    facts,
    tools,
  }: {
    provider: AgentProviderLabelV1 | null;
    title: string;
    state?: AgentStateV1;
    /** Said in place of the state's own word, such as while it starts. */
    stateText?: string;
    ontitle?: () => void;
    /** Drawn in place of the title while it is renamed. */
    editing?: Snippet;
    facts?: Snippet;
    tools?: Snippet;
  } = $props();
  const said = $derived(stateText ?? (state ? stateLabel(state) : ""));
  const busy = $derived(stateText !== undefined || state?.kind === "working");
</script>

<header>
  <div class="identity">
    {#if provider}<span class="mark"
        ><ProviderMark provider={providerMark(provider)} size={20} /></span
      >{/if}
    <div class="titles">
      {#if editing}{@render editing()}{:else}<h1 ondblclick={ontitle}>{title}</h1>{/if}
      <div class="facts">
        {@render facts?.()}
        {#if said}<span class="state" data-state={state?.kind ?? "starting"}
            >{#if busy}<Shimmer text={said} />{:else}{said}{/if}</span
          >{/if}
      </div>
    </div>
  </div>
  {#if tools}<div class="tools">{@render tools()}</div>{/if}
</header>

<style>
  header {
    display: flex;
    flex: none;
    align-items: center;
    gap: 16px;
    min-block-size: 76px;
    padding: 16px 100px 14px 24px;
    border-block-end: 1px solid var(--color-border);
  }

  .identity {
    display: flex;
    flex: 1;
    align-items: center;
    gap: 12px;
    min-inline-size: 0;
  }

  .mark {
    display: grid;
    flex: none;
    inline-size: 36px;
    block-size: 36px;
    border-radius: var(--radius-control-compact);
    background: var(--color-fill);
    place-items: center;
  }

  .titles {
    display: grid;
    flex: 1;
    gap: 2px;
    min-inline-size: 0;
  }

  h1 {
    min-inline-size: 0;
    margin: 0;
    overflow: hidden;
    font-size: var(--text-reading);
    font-weight: 650;
    line-height: 20px;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .facts {
    display: flex;
    align-items: center;
    gap: 4px;
    min-inline-size: 0;
    color: var(--color-muted);
    font-size: var(--text-label);
    line-height: 16px;
    white-space: nowrap;
  }

  .state {
    flex: none;
    padding-inline-start: 4px;
  }

  .state[data-state="needs_you"] {
    color: var(--color-accent);
    font-weight: 600;
  }

  .state[data-state="failed"] {
    color: var(--color-danger);
  }

  .tools {
    display: flex;
    flex: none;
    align-items: center;
    gap: 6px;
  }
</style>
