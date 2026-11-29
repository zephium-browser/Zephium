<script lang="ts">
  import { isComposing } from "$shared/lib/keyboard";
  import { parkCaret } from "$shared/lib/parked-caret";
  import KeyHint from "$shared/ui/KeyHint";
  import * as m from "$shared/i18n/messages";
  import type { InboxTriage } from "../lib/triage.svelte";

  let {
    triage,
    input = $bindable(),
    onleave,
  }: {
    triage: InboxTriage;
    input?: HTMLInputElement;
    /** Escape on an empty line goes back to the list. */
    onleave: () => void;
  } = $props();

  const uid = $props.id();
  let preview = $derived(triage.preview?.line === triage.line ? triage.preview : null);
  let applying = $state(false);
  const park = (node: HTMLInputElement) => ({ destroy: parkCaret(node) });

  async function submit() {
    if (applying) return;
    applying = true;
    try {
      await triage.submit();
    } finally {
      applying = false;
    }
  }
</script>

<div class="line" data-tauri-drag-region="false">
  <div class="field">
    <input
      bind:this={input}
      use:park
      type="text"
      enterkeyhint="send"
      autocomplete="off"
      spellcheck="false"
      maxlength={500}
      aria-label={m.inbox_answer_label()}
      aria-describedby="{uid}-preview"
      placeholder={m.inbox_answer_placeholder()}
      value={triage.line}
      disabled={applying}
      oninput={(event) => triage.type(event.currentTarget.value)}
      onkeydown={(event) => {
        if (isComposing(event)) return;
        if (event.key === "Enter") {
          event.preventDefault();
          void submit();
        } else if (event.key === "Escape" && triage.line) {
          event.preventDefault();
          triage.clearLine();
        } else if (event.key === "Escape" || event.key === "ArrowDown") {
          event.preventDefault();
          onleave();
        }
      }}
    />
    {#if !triage.line}<KeyHint keys={["/"]} />{/if}
  </div>
  <div class="preview" id="{uid}-preview" aria-live="polite">
    {#if preview?.kind === "plan"}<p>{preview.text}</p>
    {:else if preview?.kind === "which"}<p>{m.inbox_which({ phrase: preview.phrase })}</p>
      <div class="candidates">
        {#each preview.candidates as item (JSON.stringify(item.id))}<button
            type="button"
            onclick={() => {
              triage.choose(item);
              input?.focus();
            }}>{item.title}</button
          >{/each}
      </div>
    {:else if preview?.kind === "none"}<p class="hint">{preview.text}</p>{/if}
  </div>
</div>

<style>
  .line {
    display: grid;
    gap: 4px;
    padding: 0 8px 8px;
  }

  .field {
    display: flex;
    align-items: center;
    gap: 8px;
    block-size: 32px;
    padding-inline: 11px 8px;
    border-radius: var(--radius-field);
    background: var(--color-field);
    transition:
      background-color var(--motion-fast) var(--ease-out),
      box-shadow var(--motion-fast) var(--ease-out);
  }

  .field:hover {
    background: var(--color-field-hover);
  }

  .field:focus-within {
    box-shadow: var(--shadow-field-focus);
  }

  input {
    flex: 1;
    min-inline-size: 0;
    padding: 0;
    border: 0;
    outline: none;
    background: transparent;
    color: var(--color-text);
    font: inherit;
    font-size: var(--text-body);
  }

  input::placeholder {
    color: var(--color-faint);
  }

  .preview:empty {
    display: none;
  }

  .preview p {
    margin: 0;
    padding-inline: 11px;
    color: var(--color-label-secondary);
    font-size: var(--text-caption);
    line-height: 16px;
  }

  .preview .hint {
    color: var(--color-faint);
  }

  .candidates {
    display: flex;
    flex-wrap: wrap;
    gap: 4px;
    padding: 4px 8px 0;
  }

  .candidates button {
    max-inline-size: 100%;
    padding: 2px 8px;
    overflow: hidden;
    border: 0;
    border-radius: var(--radius-capsule);
    background: var(--color-fill);
    color: var(--color-text);
    font: inherit;
    font-size: var(--text-caption);
    text-overflow: ellipsis;
    white-space: nowrap;
    cursor: default;
  }

  .candidates button:hover {
    background: var(--color-fill-hover);
  }

  .candidates button:focus-visible {
    outline: 2px solid var(--color-ring);
    outline-offset: 1px;
  }

  @media (prefers-reduced-motion: reduce) {
    .field {
      transition: none;
    }
  }
</style>
