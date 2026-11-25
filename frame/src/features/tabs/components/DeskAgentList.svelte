<script lang="ts">
  import { Add01Icon } from "@hugeicons/core-free-icons";
  import Icon from "$shared/ui/Icon";
  import ProviderMark from "$shared/ui/ProviderMark";
  import { Character, leadLook, type Mood } from "$shared/ui/presence";
  import type { DeskRun, DeskRunState } from "$domain/desk-runs";
  import * as m from "$shared/i18n/messages";

  let {
    runs,
    seed,
    onopen,
    onnew,
  }: {
    runs: readonly DeskRun[];
    /** The desk, whose lead every request on it shares. */
    seed: string;
    onopen: (objective: string) => void;
    onnew: () => void;
  } = $props();

  const SHOWN = 4;
  const PLANNED = [
    { id: "claude", name: "Claude Code", provider: "anthropic" },
    { id: "codex", name: "Codex", provider: "open_ai" },
    { id: "gemini", name: "Gemini CLI", provider: "google" },
  ] as const;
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
  let told = $state<(typeof PLANNED)[number] | null>(null);
  const look = $derived(leadLook(seed));
  const shown = $derived(all ? runs : runs.slice(0, SHOWN));
</script>

<section class="desk-agents" aria-label={m.desk_runs()}>
  {#if runs.length}<ul class="runs" role="list">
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
      >{/if}{/if}
  <div class="new-row">
    <button type="button" class="new" onclick={onnew}
      ><span class="plus"><Icon icon={Add01Icon} size={14} strokeWidth={2} /></span><span
        >{m.desk_run_new()}</span
      ></button
    >
    <ul class="planned" role="list" aria-label={m.desk_runs_planned()}>
      {#each PLANNED as agent (agent.id)}
        <li>
          <button
            type="button"
            class="face"
            aria-label={m.desk_run_planned({ name: agent.name })}
            title={m.desk_run_planned({ name: agent.name })}
            aria-expanded={told?.id === agent.id}
            onclick={() => (told = told?.id === agent.id ? null : agent)}
            onkeydown={(event) => {
              if (event.key !== "Escape" || !told) return;
              event.preventDefault();
              told = null;
            }}><ProviderMark provider={agent.provider} size={14} /></button
          >
        </li>
      {/each}
    </ul>
  </div>
  {#if told}<p class="told" role="status">
      {m.desk_run_planned_note({ name: told.name })}
    </p>{/if}
  <div class="rule" aria-hidden="true"></div>
</section>

<style>
  .desk-agents {
    display: flex;
    flex: none;
    flex-direction: column;
    gap: 2px;
    min-inline-size: 0;
    padding-inline: var(--sidebar-inset);
  }

  .runs,
  .planned {
    display: flex;
    margin: 0;
    padding: 0;
    list-style: none;
  }

  .runs {
    flex-direction: column;
    gap: 2px;
  }

  .run,
  .new {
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

  .new {
    flex: 1;
    color: var(--color-muted);
  }

  .run:hover,
  .new:hover {
    background: var(--row-hover);
    color: var(--color-text);
  }

  .run:focus-visible,
  .new:focus-visible {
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

  .new-row {
    display: flex;
    align-items: center;
    gap: 4px;
    min-inline-size: 0;
  }

  .plus {
    display: grid;
    flex: none;
    inline-size: 16px;
    block-size: 16px;
    place-items: center;
  }

  .planned {
    flex: none;
    gap: 0;
    padding-inline-end: 4px;
  }

  .face {
    display: grid;
    inline-size: 24px;
    block-size: 24px;
    padding: 0;
    border: 0;
    border-radius: 50%;
    background: transparent;
    color: var(--color-label-secondary);
    cursor: default;
    place-items: center;
    transition: background-color var(--motion-fast) var(--ease-out);
  }

  /* Not connected: the mark is there, quieter, until it can run. */
  .face > :global(svg) {
    opacity: 0.45;
    filter: grayscale(0.7);
    transition:
      opacity var(--motion-fast) var(--ease-out),
      filter var(--motion-fast) var(--ease-out);
  }

  .face:hover,
  .face[aria-expanded="true"] {
    background: var(--row-hover);
  }

  .face:focus-visible {
    outline-offset: -2px;
  }

  .face:hover > :global(svg),
  .face[aria-expanded="true"] > :global(svg) {
    opacity: 1;
    filter: none;
  }

  .told {
    margin: 0 0 2px;
    padding: 6px 10px 7px 34px;
    color: var(--color-muted);
    font-size: var(--text-caption);
    line-height: 16px;
  }

  .rule {
    block-size: 1px;
    margin: 4px 8px 5px;
    background: var(--color-border);
  }

  @media (prefers-reduced-motion: reduce) {
    .run,
    .new,
    .face,
    .face > :global(svg) {
      transition: none;
    }
  }

  :global(:root[data-reduce-motion="true"]) :is(.run, .new, .face) {
    transition: none;
  }
</style>
