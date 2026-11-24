<script lang="ts">
  import { untrack } from "svelte";
  import { loadDeskFace, loadDeskFull } from "$features/objects/desk";
  import { deskAgents, type AgentMade, type AgentRequest } from "$domain/desk-agents";
  import * as m from "$shared/i18n/messages";

  let {
    made,
    request = null,
  }: {
    made: AgentMade | null;
    request?: AgentRequest | null;
  } = $props();

  let attempt = $state(0);
  const requestId = $derived(request?.id);
  const artifactId = $derived(made?.id);
  const execution = $derived(made?.execution);
  const withheld = $derived(made?.withheld);
  const detail = $derived.by(() => {
    void attempt;
    if (!execution || !requestId || !artifactId || withheld !== "size") return;
    const owner = deskAgents.current;
    return untrack(() => owner?.readArtifact(requestId, artifactId));
  });
</script>

{#snippet unread(message: string, retry = false)}
  <p class="status" role="status">
    {message}
    {#if retry}<button type="button" onclick={() => attempt++}>{m.home_try_again()}</button>{/if}
  </p>
{/snippet}

{#if request}
  {#if made?.withheld === "unavailable"}
    {@render unread(m.agent_made_unavailable())}
  {:else}
    {#await Promise.all([loadDeskFull(), detail])}
      {@render unread(m.agent_made_loading())}
    {:then [{ default: DeskFull }, result]}
      {#if result?.kind === "artifact" && made}
        <DeskFull {request} made={{ ...made, data: result.data, withheld: null }} />
      {:else if result?.kind === "refused"}
        {@render unread(
          deskAgents.current?.refusalText(result.refusal) ?? m.agent_made_unreadable(),
          true,
        )}
      {:else if result?.kind === "failed"}
        {@render unread(m.desk_agent_failed(), true)}
      {:else if made?.withheld === "size"}
        {@render unread(m.agent_made_unavailable())}
      {:else}
        <DeskFull {request} {made} />
      {/if}
    {:catch}
      {@render unread(m.agent_made_unreadable())}
    {/await}
  {/if}
{:else if made}
  {#await loadDeskFace()}<span class="summary" dir="auto">{made.summary}</span>
  {:then { default: DeskFace }}<DeskFace {made} />
  {:catch}<span class="summary" dir="auto">{made.summary || made.title}</span>{/await}
{/if}

<style>
  .status {
    display: flex;
    justify-content: center;
    align-items: center;
    gap: 8px;
    margin: 48px 16px;
    color: var(--color-muted);
    font-size: var(--text-label);
    text-align: center;
  }

  .summary {
    display: block;
    padding: 12px;
    color: var(--color-label-secondary);
    font-size: var(--text-label);
    overflow-wrap: anywhere;
  }

  button {
    padding: 4px 8px;
    border: 0;
    border-radius: var(--radius-capsule);
    background: var(--color-fill);
    color: var(--color-text);
  }
</style>
