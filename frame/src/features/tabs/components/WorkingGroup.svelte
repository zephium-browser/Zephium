<script lang="ts">
  import * as m from "$shared/i18n/messages";
  import { openCodingSession } from "$domain/agent-sessions";
  import ProviderMark from "$shared/ui/ProviderMark";
  import DeskMark from "./DeskMark.svelte";
  import { workingWords } from "../lib/desk-words";
  import { WORKING_SHOWN, type WorkingRow } from "../lib/working";

  let {
    rows,
    now,
    profile,
    onopen,
  }: {
    rows: readonly WorkingRow[];
    now: number;
    profile?: string;
    /** Opens a desk an agent works on. */
    onopen: (row: WorkingRow) => void;
  } = $props();

  let all = $state(false);
  const shown = $derived(all ? rows : rows.slice(0, WORKING_SHOWN));

  function open(row: WorkingRow) {
    if (row.kind === "desk") onopen(row);
    else openCodingSession(row.id);
  }
</script>

<!-- What runs without the person looking: desks with an agent at work and
     coding sessions, each with what it is doing in words. -->
<section class="working" aria-labelledby="left-working-title">
  <h2 id="left-working-title" class="head">{m.left_working()}</h2>
  <ul class="rows" role="list">
    {#each shown as row (row.key)}
      {@const words = workingWords(row.waiting, row.since, now)}
      <li class="row" data-waiting={row.waiting || undefined}>
        <button
          type="button"
          class="open"
          data-left-row
          aria-label={m.desk_run_row({ title: row.name, state: words })}
          onclick={() => open(row)}
        >
          {#if row.kind === "session" && row.provider}<span class="mark"
              ><ProviderMark provider={row.provider} size={14} /></span
            >{:else}<DeskMark {profile} desk={row.id} />{/if}
          <span class="name" dir="auto">{row.name}</span>
          <span class="state">{words}</span>
        </button>
      </li>
    {/each}
    {#if rows.length > WORKING_SHOWN}<li class="row">
        <button
          type="button"
          class="open more"
          data-left-row
          aria-expanded={all}
          onclick={() => (all = !all)}
          ><span class="glyph"></span><span class="name"
            >{all ? m.desk_runs_fewer() : m.desk_runs_all({ count: rows.length })}</span
          ></button
        >
      </li>{/if}
  </ul>
</section>

<style>
  .working {
    display: flex;
    flex-direction: column;
    padding-block: 6px 2px;
  }

  .head {
    margin: 0;
    padding: 0 calc(var(--sidebar-inset) + 8px);
    color: var(--color-faint);
    font-size: var(--text-caption);
    font-weight: 600;
    line-height: 24px;
  }

  .rows {
    display: flex;
    flex-direction: column;
    gap: var(--sidebar-row-gap);
    margin: 0;
    padding: 0 var(--sidebar-inset);
    list-style: none;
  }

  .row {
    display: flex;
    block-size: var(--row-sidebar);
    border-radius: var(--radius-row);
    color: var(--color-label-secondary);
    transition:
      background-color var(--motion-fast) var(--ease-out),
      color var(--motion-fast) var(--ease-out);
  }

  .row:hover {
    background: var(--row-hover);
    color: var(--color-text);
  }

  .row:active {
    background: var(--row-pressed);
  }

  .open {
    display: flex;
    flex: 1;
    align-items: center;
    gap: 10px;
    min-inline-size: 0;
    padding-inline: 8px;
    border: 0;
    border-radius: inherit;
    background: transparent;
    color: inherit;
    font: inherit;
    font-size: var(--sidebar-row-text);
    font-weight: var(--sidebar-row-weight);
    letter-spacing: -0.005em;
    text-align: start;
    cursor: default;
  }

  .open:focus-visible {
    outline-offset: -2px;
  }

  .mark {
    display: grid;
    flex: none;
    inline-size: 16px;
    block-size: 16px;
    color: var(--color-muted);
    place-items: center;
  }

  .glyph {
    flex: none;
    inline-size: 16px;
  }

  .more {
    color: var(--color-muted);
  }

  .name {
    flex: 1;
    min-inline-size: 0;
    overflow: hidden;
    white-space: nowrap;
    mask-image: var(--mask-fade-end);
  }

  .name:dir(rtl) {
    mask-image: var(--mask-fade-end-rtl);
  }

  .state {
    flex: none;
    color: var(--color-faint);
    font-size: var(--text-caption);
    font-variant-numeric: tabular-nums;
    white-space: nowrap;
  }

  .row[data-waiting] .state {
    color: var(--color-label-secondary);
    font-weight: 600;
  }

  @media (prefers-reduced-motion: reduce) {
    .row {
      transition: none;
    }
  }

  @media (forced-colors: active) {
    .name {
      mask-image: none;
    }
  }
</style>
