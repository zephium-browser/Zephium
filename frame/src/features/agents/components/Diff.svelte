<script lang="ts">
  import type { Snippet } from "svelte";
  import * as m from "$shared/i18n/messages";
  import { diffLines } from "../lib/content";

  let { diff, summary }: { diff: string; summary?: Snippet } = $props();
  let open = $state(false);
  let expanded = $state(false);
  const content = $derived(diffLines(diff, expanded));
  const hasMore = $derived(expanded || content.truncated);
</script>

{#snippet diffBody()}
  <!-- svelte-ignore a11y_no_noninteractive_tabindex (Keyboard access to a scroll region.) -->
  <div class="diff" role="region" aria-label={m.agent_diff()} tabindex="0">
    <pre>{#each content.lines as line, index (index)}<span
          class:added={line.startsWith("+") && !line.startsWith("+++")}
          class:removed={line.startsWith("-") && !line.startsWith("---")}
          class:hunk={line.startsWith("@@")}>{line || " "}</span
        >{/each}</pre>
  </div>
  {#if hasMore}
    <button class="more" type="button" onclick={() => (expanded = !expanded)}>
      {expanded ? m.agent_show_less() : m.agent_show_all()}
    </button>
  {/if}
{/snippet}

<details bind:open>
  <summary
    >{@render summary?.()}{#if !summary}{m.agent_diff()}{/if}</summary
  >
  {#if open}{@render diffBody()}{/if}
</details>

<style>
  summary {
    cursor: pointer;
  }

  .diff {
    max-block-size: 320px;
    overflow: auto;
    border: 1px solid var(--color-border);
    border-radius: var(--radius-inset);
    background: var(--color-fill);
    user-select: text;
  }

  pre {
    inline-size: max-content;
    min-inline-size: 100%;
    margin: 0;
    font: var(--text-label) / 1.55 var(--font-mono);
    tab-size: 4;
  }

  span {
    display: block;
    padding-inline: 12px;
  }

  .added {
    color: var(--color-success);
    background: color-mix(in srgb, var(--color-success) 11%, transparent);
  }

  .removed {
    color: var(--color-danger);
    background: color-mix(in srgb, var(--color-danger) 11%, transparent);
  }

  .hunk {
    color: var(--color-muted);
    background: var(--color-fill-hover);
  }

  .more {
    padding: 4px 8px;
    color: var(--color-accent);
    font-size: var(--text-label);
  }
</style>
