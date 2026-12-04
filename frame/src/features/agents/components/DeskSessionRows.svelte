<script lang="ts">
  import { codingSessionRows, openCodingSession } from "$domain/agent-sessions";
  import * as m from "$shared/i18n/messages";
  import Button from "$shared/ui/Button";
  import ListRow from "$shared/ui/ListRow";
  import ProviderMark from "$shared/ui/ProviderMark";

  let { desk }: { desk: string } = $props();

  const SHOWN = 4;
  let all = $state(false);
  const rows = $derived(codingSessionRows(desk));
  const shown = $derived(all ? rows : rows.slice(0, SHOWN));
</script>

{#if rows.length}<section class="desk-sessions" aria-label={m.agent_desk_sessions()}>
    <ul role="list">
      {#each shown as row (row.session)}
        {#snippet mark()}<ProviderMark provider={row.mark} size={14} />{/snippet}
        {#snippet state()}<span class="state" data-state={row.state}>{row.words}</span>{/snippet}
        <li>
          <ListRow
            label={row.title}
            leading={mark}
            trailing={state}
            aria-label={m.desk_run_row({ title: row.title, state: row.words })}
            onclick={() => openCodingSession(row.session)}
          />
        </li>
      {/each}
    </ul>
    {#if rows.length > SHOWN}<span class="more"
        ><Button variant="ghost" size="compact" aria-expanded={all} onclick={() => (all = !all)}
          >{all ? m.desk_runs_fewer() : m.desk_runs_all({ count: rows.length })}</Button
        ></span
      >{/if}
  </section>{/if}

<style>
  .desk-sessions {
    display: flex;
    flex: none;
    flex-direction: column;
    gap: 2px;
    min-inline-size: 0;
    padding-inline: var(--sidebar-inset);
  }

  ul {
    display: flex;
    flex-direction: column;
    gap: 2px;
    margin: 0;
    padding: 0;
    list-style: none;
  }

  .state {
    font-weight: 500;
    white-space: nowrap;
  }

  .state[data-state="needs_you"] {
    color: var(--color-text);
    font-weight: 600;
  }

  .state[data-state="failed"] {
    color: color-mix(in srgb, var(--color-danger) 80%, var(--color-faint));
  }

  .more {
    align-self: flex-start;
    margin-inline-start: 28px;
  }
</style>
