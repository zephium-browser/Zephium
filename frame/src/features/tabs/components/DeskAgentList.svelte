<script lang="ts">
  import { Character, leadLook, type Mood } from "$shared/ui/presence";
  import type { DeskRun, DeskRunState } from "$domain/desk-runs";
  import * as m from "$shared/i18n/messages";

  let {
    runs,
    seed,
    onopen,
  }: {
    runs: readonly DeskRun[];
    /** The desk, whose lead every request on it shares. */
    seed: string;
    onopen: (objective: string) => void;
  } = $props();

  const SHOWN = 4;
  const MOODS: Record<DeskRunState, Mood> = {
    idle: "rest",
    working: "working",
    waiting: "waiting",
    done: "rest",
    stopped: "stopped",
    failed: "stopped",
  };
  const WORDS: Record<DeskRunState, () => string> = {
    idle: () => "",
    working: m.desk_run_working,
    waiting: m.desk_run_waiting,
    done: m.desk_run_done,
    stopped: m.desk_run_stopped,
    failed: m.desk_run_failed,
  };

  let all = $state(false);
  const look = $derived(leadLook(seed));
  const shown = $derived(all ? runs : runs.slice(0, SHOWN));
</script>

<!-- What the agents were asked on the desk in front, under its row: only
     while there is something, since agents start from the field. -->
{#if runs.length}<section class="desk-agents" aria-label={m.desk_runs()}>
    <ul class="runs" role="list">
      {#each shown as run (run.objective)}
        {@const word = WORDS[run.state]()}
        <li>
          <button
            type="button"
            class="run"
            data-state={run.state}
            aria-label={word ? m.desk_run_row({ title: run.title, state: word }) : run.title}
            onclick={() => onopen(run.objective)}
          >
            <Character kind="lead" {look} mood={MOODS[run.state]} size={16} />
            <span class="title">{run.title}</span>
            {#if word}<span class="state" aria-hidden="true">{word}</span>{/if}
          </button>
        </li>
      {/each}
    </ul>
    {#if runs.length > SHOWN}<button
        type="button"
        class="more"
        aria-expanded={all}
        onclick={() => (all = !all)}
        >{all ? m.desk_runs_fewer() : m.desk_runs_all({ count: runs.length })}</button
      >{/if}
  </section>{/if}

<style>
  .desk-agents {
    display: flex;
    flex: none;
    flex-direction: column;
    gap: 2px;
    min-inline-size: 0;
    padding-inline: var(--sidebar-inset);
  }

  .runs {
    display: flex;
    flex-direction: column;
    gap: 2px;
    margin: 0;
    padding: 0;
    list-style: none;
  }

  .run {
    display: flex;
    align-items: center;
    gap: 10px;
    inline-size: 100%;
    min-inline-size: 0;
    block-size: var(--row-sidebar);
    padding-inline: 8px;
    border: 0;
    border-radius: var(--radius-row);
    background: transparent;
    color: var(--color-label-secondary);
    font: inherit;
    font-size: var(--sidebar-row-text);
    font-weight: var(--sidebar-row-weight);
    letter-spacing: -0.005em;
    text-align: start;
    cursor: default;
    transition:
      background-color var(--motion-fast) var(--ease-out),
      color var(--motion-fast) var(--ease-out);
  }

  .run:hover {
    background: var(--row-hover);
    color: var(--color-text);
  }

  .run:focus-visible {
    outline-offset: -2px;
  }

  /* A run at rest steps back; only one at work or waiting keeps its full face. */
  .run:is([data-state="done"], [data-state="idle"]) > :global(.character) {
    opacity: 0.7;
  }

  .title {
    flex: 1;
    min-inline-size: 0;
    overflow: hidden;
    white-space: nowrap;
    mask-image: var(--mask-fade-end);
  }

  .title:dir(rtl) {
    mask-image: var(--mask-fade-end-rtl);
  }

  .state {
    display: flex;
    flex: none;
    max-inline-size: 45%;
    overflow: hidden;
    white-space: nowrap;
    align-items: center;
    gap: 6px;
    color: var(--color-faint);
    font-size: var(--text-caption);
    font-weight: 500;
  }

  .run[data-state="waiting"] .state {
    color: var(--color-text);
    font-weight: 600;
  }

  .run[data-state="waiting"] .state::before {
    content: "";
    inline-size: 6px;
    block-size: 6px;
    border-radius: 50%;
    background: var(--color-accent);
  }

  .run[data-state="failed"] .state {
    color: color-mix(in srgb, var(--color-danger) 80%, var(--color-faint));
  }

  .more {
    align-self: flex-start;
    block-size: 24px;
    margin-inline-start: 34px;
    padding-inline: 0;
    border: 0;
    background: transparent;
    color: var(--color-faint);
    font: inherit;
    font-size: var(--text-caption);
    font-weight: 500;
    cursor: default;
  }

  .more:hover {
    color: var(--color-text);
  }

  .more:focus-visible {
    outline-offset: 2px;
  }

  @media (prefers-reduced-motion: reduce) {
    .run {
      transition: none;
    }
  }

  :global(:root[data-reduce-motion="true"]) .run {
    transition: none;
  }
</style>
