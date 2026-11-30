<script lang="ts">
  import { untrack, type Snippet } from "svelte";
  import { agentIntent, type HandoffDraft } from "$domain/agent-sessions";
  import { tabs } from "$domain/tabs";
  import * as m from "$shared/i18n/messages";
  import type { AgentRefusalV1, AttachmentV1, HandoffRef } from "$shared/ipc/bindings";
  import { isComposing } from "$shared/lib/keyboard";
  import Button from "$shared/ui/Button";
  import { ATTACHMENT_LIMIT } from "../lib/content";
  import { refusalLabel } from "../lib/words";
  import Diff from "./Diff.svelte";

  let {
    provider,
    folder = "",
    handoff,
    onremovehandoff,
    onsend,
    oninterrupt,
    sendLabel,
    canSend = true,
    images = false,
    settings,
    focusEditor = $bindable(),
    allowEmpty = false,
    initial = "",
  }: {
    provider?: string;
    folder?: string;
    handoff?: HandoffDraft;
    onremovehandoff?: (draft: HandoffDraft) => void;
    onsend: (
      text: string,
      attachments: AttachmentV1[],
      handoff: HandoffRef | null,
    ) => Promise<boolean>;
    oninterrupt?: () => void;
    sendLabel: string;
    canSend?: boolean;
    images?: boolean;
    settings?: Snippet;
    focusEditor?: HTMLTextAreaElement;
    allowEmpty?: boolean;
    /** Words that arrive already written. */
    initial?: string;
  } = $props();

  const uid = $props.id();
  let text = $state(untrack(() => initial));
  let attachments = $state.raw<AttachmentV1[]>([]);
  let menu = $state(false);
  let showingHandoff = $state(false);
  let attaching = $state(false);
  let sending = $state(false);
  let error = $state<AgentRefusalV1 | null>(null);
  const tab = $derived(tabs.activeTab());
  const available = $derived(
    canSend &&
      !attaching &&
      !sending &&
      (allowEmpty || !!text.trim() || attachments.length > 0 || !!handoff),
  );
  const choices: readonly { kind: AttachmentV1["kind"]; label: () => string }[] = [
    { kind: "image", label: m.agent_attachment_image },
    { kind: "file", label: m.agent_attachment_file },
    { kind: "page", label: m.agent_attachment_page },
    { kind: "selection", label: m.agent_attachment_selection },
  ];

  async function attach(kind: AttachmentV1["kind"]) {
    if (attaching || sending || attachments.length >= ATTACHMENT_LIMIT) return;
    if (kind === "image" && !images) return;
    const page = kind === "page" || kind === "selection";
    const target = tab?.url && (tab.content ?? "web") === "web" ? tab.id : null;
    if (page && !target) return;
    menu = false;
    error = null;
    attaching = true;
    const result = await agentIntent((client) => client.attach(kind, page ? target : null));
    attaching = false;
    if (result.kind === "refused") error = result.reason;
    else if (result.value && !attachments.some((item) => item.id === result.value?.id)) {
      attachments = [...attachments, result.value];
    }
    focusEditor?.focus();
  }

  async function send() {
    if (!available) return;
    const editor = focusEditor;
    const draft = editor?.value ?? text;
    const items = attachments;
    const chip = handoff;
    const combined =
      chip?.kind === "text" ? [chip.text, draft.trim()].filter(Boolean).join("\n\n") : draft.trim();
    sending = true;
    menu = false;
    error = null;
    try {
      if (await onsend(combined, items, chip?.kind === "result" ? chip.chip.source : null)) {
        if ((editor?.value ?? text) === draft) {
          if (editor) editor.value = "";
          text = "";
        }
        attachments = [];
        if (chip) onremovehandoff?.(chip);
      }
    } finally {
      sending = false;
    }
  }

  function keydown(event: KeyboardEvent) {
    if (isComposing(event) || event.key !== "Enter" || event.shiftKey) return;
    event.preventDefault();
    void send();
  }
</script>

<form
  class="composer"
  onsubmit={(event) => {
    event.preventDefault();
    void send();
  }}
>
  {#if handoff || attachments.length}
    <div class="chips">
      {#if handoff}
        <div class="handoff">
          <details>
            <summary
              >{handoff.kind === "text"
                ? m.agent_handoff_text()
                : m.agent_handoff_from({ provider: handoff.chip.provider.label })}</summary
            >
            {#if showingHandoff}
              <p>{handoff.kind === "text" ? handoff.text : handoff.chip.excerpt}</p>
              {#if handoff.kind === "result" && handoff.chip.files.length}
                <ul>
                  {#each handoff.chip.files as file, index (index)}<li>{file}</li>{/each}
                </ul>
              {/if}
              {#if handoff.kind === "result" && handoff.chip.diff}<Diff
                  diff={handoff.chip.diff}
                />{/if}
            {/if}
          </details>
          {#if handoff.kind === "result" && folder && folder !== handoff.chip.folder_display}
            <span>{m.agent_different_folder({ folder: handoff.chip.folder_display })}</span>
          {/if}
          <button
            type="button"
            class="remove"
            aria-label={m.agent_handoff_remove()}
            disabled={sending}
            onclick={() => handoff && onremovehandoff?.(handoff)}>×</button
          >
        </div>
      {/if}
      {#each attachments as attachment (attachment.id)}
        <div class="chip">
          <span>{attachment.label}</span>
          <button
            type="button"
            class="remove"
            disabled={sending}
            aria-label={m.agent_attachment_remove({ label: attachment.label })}
            onclick={() => (attachments = attachments.filter((item) => item.id !== attachment.id))}
            >×</button
          >
        </div>
      {/each}
    </div>
  {/if}
  <div class="grow" data-value={text}>
    <textarea
      rows="1"
      aria-label={m.agent_message()}
      placeholder={provider ? m.agent_message_placeholder({ provider }) : undefined}
      bind:this={focusEditor}
      value={initial}
      oninput={(event) => (text = event.currentTarget.value)}
      onkeydown={keydown}></textarea>
  </div>
  <div class="actions">
    <div class="attachment">
      <button
        type="button"
        class="plus"
        aria-label={m.agent_attach()}
        aria-expanded={menu}
        title={attachments.length >= ATTACHMENT_LIMIT
          ? m.agent_attachment_limit()
          : m.agent_attach()}
        aria-controls={menu ? uid : undefined}
        disabled={sending || attaching || attachments.length >= ATTACHMENT_LIMIT}
        onclick={() => (menu = !menu)}>+</button
      >
      {#if menu}
        <div class="choices" id={uid}>
          {#each choices as choice (choice.kind)}
            {#if choice.kind !== "image" || images}
              <Button
                variant="ghost"
                disabled={(choice.kind === "page" || choice.kind === "selection") &&
                  (!tab?.url || (tab.content ?? "web") !== "web")}
                onclick={() => void attach(choice.kind)}>{choice.label()}</Button
              >
            {/if}
          {/each}
        </div>
      {/if}
    </div>
    {@render settings?.()}
    <div class="send">
      {#if oninterrupt}
        <Button aria-label={m.agent_stop_work()} variant="secondary" onclick={oninterrupt}>
          <span class="square" aria-hidden="true"></span>{m.agent_interrupt()}
        </Button>
      {/if}
      <Button type="submit" variant="primary" disabled={!available}>{sendLabel}</Button>
    </div>
  </div>
  {#if error}<p class="error" role="alert">{refusalLabel(error)}</p>{/if}
  {#if attachments.length >= ATTACHMENT_LIMIT}<p class="limit">{m.agent_attachment_limit()}</p>{/if}
</form>

<style>
  .composer {
    display: grid;
    gap: 8px;
    padding: 8px;
    border: 1px solid var(--color-border-strong);
    border-radius: var(--radius-card);
    background: var(--color-surface);
  }

  .composer:focus-within {
    border-color: var(--color-ring);
  }

  .grow {
    display: grid;
    min-inline-size: 0;
  }

  .grow::after,
  textarea {
    grid-area: 1 / 1;
    min-inline-size: 0;
    max-block-size: calc(12 * 1.45em + 16px);
    padding: 8px;
    border: 0;
    font: inherit;
    line-height: 1.45;
    overflow-wrap: anywhere;
    white-space: pre-wrap;
  }

  .grow::after {
    content: attr(data-value) " ";
    visibility: hidden;
    overflow: hidden;
  }

  textarea {
    resize: none;
    outline: 0;
    background: transparent;
    color: var(--color-text);
    user-select: text;
  }

  :is(.actions, .chips, .chip, .handoff, .send) {
    display: flex;
    align-items: center;
    gap: 8px;
  }

  .actions,
  .chips,
  .handoff {
    flex-wrap: wrap;
  }

  .handoff,
  .chip {
    padding: 4px 8px;
    border-radius: var(--radius-inset);
    background: var(--color-fill);
  }

  .handoff > span,
  .limit {
    color: var(--color-muted);
    font-size: var(--text-label);
  }

  .handoff p,
  .handoff ul {
    max-block-size: 144px;
    overflow: auto;
    overflow-wrap: anywhere;
    user-select: text;
  }

  summary {
    cursor: pointer;
  }

  .remove,
  .plus {
    display: grid;
    place-items: center;
    inline-size: 28px;
    block-size: 28px;
    border-radius: var(--radius-inset);
    color: var(--color-muted);
    font-size: var(--text-title);
  }

  .remove:hover,
  .plus:hover {
    background: var(--color-fill-hover);
    color: var(--color-text);
  }

  .plus:disabled {
    opacity: 0.45;
  }

  .attachment {
    position: relative;
  }

  .choices {
    position: absolute;
    z-index: 1;
    inset-block-end: calc(100% + 8px);
    inset-inline-start: 0;
    display: grid;
    inline-size: max-content;
    padding: 4px;
    border: 1px solid var(--color-border-strong);
    border-radius: var(--radius-control);
    background: var(--color-surface);
  }

  .send {
    margin-inline-start: auto;
  }

  .square {
    inline-size: 8px;
    block-size: 8px;
    border-radius: 2px;
    background: currentcolor;
  }

  .error,
  .limit {
    margin: 0 8px;
  }

  .error {
    color: var(--color-danger);
  }
</style>
