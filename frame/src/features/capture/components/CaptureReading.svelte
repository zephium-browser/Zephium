<script lang="ts">
  import { tick } from "svelte";
  import { Cancel01Icon, Link01Icon } from "@hugeicons/core-free-icons";
  import * as m from "$shared/i18n/messages";
  import { IS_MAC } from "$shared/platform";
  import Icon from "$shared/ui/Icon";
  import type { CaptureLine } from "../lib/capture-line.svelte";
  import { readingParts, sourceOf } from "../lib/tokens";
  import { failureWords, readingWords } from "../lib/words";

  let {
    line,
    ids,
    onclose,
    oncommitted,
    onreturn,
  }: {
    line: CaptureLine;
    ids: { reading: string; list: string; option: (index: number) => string; notes: string };
    onclose?: () => void;
    oncommitted?: (keep: boolean) => void;
    /** Takes the keyboard back to the line. */
    onreturn?: () => void;
  } = $props();

  let notes = $state<HTMLTextAreaElement>();
  let source = $derived(sourceOf(line.context));
  let selection = $derived(line.context.selection?.trim() || null);
  let ambiguity = $derived(line.ambiguity);
  let parts = $derived(
    line.reading && line.text.trim()
      ? readingParts(line.reading, line.text, line.today(), readingWords)
      : [],
  );
  let status = $derived(line.status);
  let saved = $derived.by(() => {
    if (status.kind !== "saved") return null;
    const where = status.reading
      ? readingParts(status.reading, status.typed, line.today(), readingWords).join(" · ")
      : m.tool_tasks();
    return m.capture_saved({ where });
  });
  /** A page refused after the line was opened: it went private, or it is gone. */
  let stale = $derived(
    status.kind === "failed" &&
      !!source &&
      (status.error === "private" || status.error === "unavailable" || status.error === "invalid"),
  );

  async function commit(keep: boolean) {
    if (await line.commit()) oncommitted?.(keep);
  }

  function grow() {
    if (!notes) return;
    notes.style.height = "auto";
    notes.style.height = `${notes.scrollHeight}px`;
  }

  function notesKey(event: KeyboardEvent) {
    if (event.isComposing || event.keyCode === 229) return;
    const mod = IS_MAC ? event.metaKey : event.ctrlKey;
    if (event.key === "Enter" && !event.shiftKey) {
      event.preventDefault();
      event.stopPropagation();
      void commit(mod);
    } else if (event.key === "Escape") {
      event.preventDefault();
      event.stopPropagation();
      onclose?.();
    } else if (
      (event.key === "Backspace" || event.key === "ArrowUp") &&
      notes?.selectionStart === 0 &&
      notes.selectionEnd === 0
    ) {
      event.preventDefault();
      if (event.key === "Backspace" && !line.notes) line.notesOpen = false;
      onreturn?.();
    }
  }

  async function withoutPage() {
    line.dropSource();
    await tick();
    void commit(false);
  }
</script>

<div class="reading">
  {#if source}
    <div class="source">
      <span class="mark" aria-hidden="true"><Icon icon={Link01Icon} size={13} /></span>
      <span class="site">{m.capture_source({ site: source.site })}</span>
      {#if source.title}<span class="title">{source.title}</span>{/if}
      <button
        type="button"
        class="drop"
        aria-label={m.capture_source_remove()}
        title={m.capture_source_remove()}
        disabled={line.saving}
        onpointerdown={(event) => event.preventDefault()}
        onclick={() => line.dropSource()}><Icon icon={Cancel01Icon} size={12} /></button
      >
    </div>
    {#if selection}<p class="selection">{selection}</p>{/if}
  {/if}

  {#if ambiguity}
    <div class="picker">
      <p class="ask" id={`${ids.list}-label`}>
        {m.capture_ambiguous({
          text: line.text.slice(ambiguity.span.start_utf16, ambiguity.span.end_utf16),
        })}
      </p>
      <div id={ids.list} class="places" role="listbox" aria-labelledby={`${ids.list}-label`}>
        {#each ambiguity.candidates as candidate, index (candidate.id)}
          <button
            type="button"
            id={ids.option(index)}
            role="option"
            tabindex="-1"
            aria-selected={index === line.aim}
            onpointerdown={(event) => event.preventDefault()}
            onpointermove={() => (line.aim = index)}
            onclick={() => {
              line.choose(index);
              onreturn?.();
            }}>{candidate.label}</button
          >
        {/each}
      </div>
    </div>
  {/if}

  {#if line.notesOpen}
    <textarea
      bind:this={notes}
      id={ids.notes}
      class="notes"
      rows="1"
      value={line.notes}
      readonly={line.saving}
      aria-label={m.capture_notes()}
      placeholder={m.capture_notes_add()}
      oninput={(event) => {
        line.setNotes(event.currentTarget.value);
        grow();
      }}
      onkeydown={notesKey}></textarea>
  {/if}

  <p class="strip" id={ids.reading}>
    {#if line.tooLong || line.readError === "invalid"}<span class="warn"
        >{m.capture_too_long()}</span
      >{:else if parts.length}<span class="sr-only">{m.capture_reading()}</span
      >{#each parts as part, index (index)}{#if index}<span class="dot" aria-hidden="true">·</span
          >{/if}<span class="part" data-lead={index === 0}>{part}</span
        >{/each}{:else if line.readError && line.text.trim()}<span
        >{m.capture_reading_unavailable()}</span
      >{:else if !line.text.trim() && status.kind === "idle"}<span class="hint"
        >{m.capture_hint()}</span
      >{/if}
  </p>

  <div class="status" role="status" aria-live="polite">
    {#if status.kind === "saving"}<span>{m.capture_saving()}</span>
    {:else if saved}<span class="done">{saved}</span>{#if line.undoable}<button
          type="button"
          class="act"
          onclick={() => void line.undo()}>{m.capture_undo()}</button
        >{/if}
    {:else if status.kind === "undone"}<span>{m.capture_undone()}</span>
    {:else if status.kind === "unconfirmed"}<span>{m.capture_unconfirmed()}</span>
    {:else if status.kind === "failed"}<span class="warn"
        >{stale ? m.capture_source_stale() : failureWords(status.error)}</span
      >{#if stale}<button type="button" class="act" onclick={() => void withoutPage()}
          >{m.capture_without_page()}</button
        >{:else if status.error !== "tasks_off" && status.error !== "outcome_unknown"}<button
          type="button"
          class="act"
          onclick={() => void commit(false)}>{m.capture_retry()}</button
        >{/if}
    {/if}
  </div>
</div>

<style>
  .reading {
    display: flex;
    flex-direction: column;
    gap: 2px;
    padding: 4px 6px 6px;
    color: var(--color-muted);
    font-size: 13px;
  }

  .source {
    display: flex;
    align-items: center;
    gap: 8px;
    min-width: 0;
    height: 30px;
    padding: 0 4px 0 10px;
    border-radius: var(--radius-capsule);
    background: var(--color-fill);
    align-self: flex-start;
    max-width: 100%;
    box-sizing: border-box;
  }

  .mark {
    display: grid;
    place-items: center;
    flex: none;
    color: var(--color-faint);
  }

  .site {
    flex: none;
    color: var(--color-text);
    font-weight: 500;
  }

  .title {
    min-width: 0;
    overflow: hidden;
    white-space: nowrap;
    text-overflow: ellipsis;
  }

  .drop {
    display: grid;
    place-items: center;
    flex: none;
    width: 22px;
    height: 22px;
    padding: 0;
    border: 0;
    border-radius: var(--radius-capsule);
    background: transparent;
    color: var(--color-faint);
    transition: background-color var(--motion-instant) var(--ease-smooth);
  }

  .drop:hover {
    background: var(--color-fill-hover);
    color: var(--color-text);
  }

  .selection {
    display: -webkit-box;
    margin: 4px 0 2px;
    padding-inline: 12px;
    overflow: hidden;
    color: var(--color-faint);
    font-style: italic;
    line-height: 1.45;
    -webkit-box-orient: vertical;
    -webkit-line-clamp: 2;
    line-clamp: 2;
  }

  .picker {
    padding: 4px 0;
  }

  .ask {
    margin: 0;
    padding: 4px 12px;
    font-size: var(--text-label);
  }

  .places {
    display: flex;
    flex-direction: column;
  }

  .places button {
    display: flex;
    align-items: center;
    height: 34px;
    padding: 0 12px;
    border-radius: var(--row-radius, var(--radius-card));
    border: 0;
    background: transparent;
    color: var(--color-text);
    font: inherit;
    text-align: start;
    cursor: default;
  }

  .places button[aria-selected="true"] {
    background: var(--color-fill-hover);
  }

  .notes {
    box-sizing: border-box;
    width: 100%;
    max-height: 120px;
    margin: 2px 0;
    padding: 8px 12px;
    border: 0;
    border-radius: var(--radius-card);
    background: var(--color-fill);
    color: var(--color-text);
    font: inherit;
    font-size: 14px;
    line-height: 1.45;
    resize: none;
    outline: none;
  }

  .notes::placeholder {
    color: var(--color-faint);
  }

  .notes:focus-visible {
    background: var(--color-fill-hover);
  }

  .strip,
  .status {
    display: flex;
    align-items: center;
    gap: 6px;
    min-height: 26px;
    margin: 0;
    padding: 0 12px;
    overflow: hidden;
    white-space: nowrap;
  }

  .strip:empty,
  .status:empty {
    display: none;
  }

  .part[data-lead="true"] {
    color: var(--color-text);
  }

  .dot,
  .hint {
    color: var(--color-faint);
  }

  .done {
    color: var(--color-text);
  }

  .warn {
    color: var(--color-text);
  }

  .act {
    height: 24px;
    padding: 0 10px;
    border: 0;
    border-radius: var(--radius-capsule);
    background: var(--color-fill);
    color: var(--color-text);
    font-size: 12.5px;
    transition: background-color var(--motion-instant) var(--ease-smooth);
  }

  .act:hover {
    background: var(--color-fill-hover);
  }

  @media (prefers-reduced-motion: reduce) {
    .drop,
    .act {
      transition: none;
    }
  }

  @media (forced-colors: active) {
    .source,
    .notes,
    .act {
      border: 1px solid CanvasText;
    }

    .places button[aria-selected="true"] {
      outline: 1px solid Highlight;
    }
  }
</style>
