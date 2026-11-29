<script lang="ts">
  import type { Snippet } from "svelte";
  import type { WriteState } from "../lib/area-writes.svelte";
  import { writeWords } from "../lib/write-words";

  /** How a section's latest write settled, with what the person can do about it. */
  let { state, children }: { state: WriteState | null; children?: Snippet } = $props();
  const words = $derived(writeWords(state));
</script>

<div class="note" aria-live="polite">
  {#if words}<p class="note-text" data-tone={words.tone}>
      {words.text}{#if words.tone === "problem" && children}<span class="note-action"
          >{@render children()}</span
        >{/if}
    </p>{/if}
</div>

<style>
  .note:empty {
    display: none;
  }

  .note-text {
    color: var(--color-faint);
    font-size: var(--text-label);
    line-height: 16px;
  }

  .note-text[data-tone="problem"] {
    color: var(--color-danger);
  }

  .note-action {
    margin-inline-start: 4px;
  }

  .note-text :global(button) {
    padding: 0;
    border: 0;
    background: none;
    color: var(--color-text);
    font: inherit;
    font-weight: 550;
    text-decoration: underline;
    text-underline-offset: 2px;
  }
</style>
