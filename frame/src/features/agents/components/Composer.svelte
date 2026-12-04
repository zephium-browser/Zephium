<script lang="ts">
  import { untrack, type Snippet } from "svelte";
  import { agentIntent, type HandoffDraft } from "$domain/agent-sessions";
  import { tabs } from "$domain/tabs";
  import * as m from "$shared/i18n/messages";
  import type { AgentRefusalV1, AttachmentV1, HandoffRef } from "$shared/ipc/bindings";
  import { isComposing } from "$shared/lib/keyboard";
  import {
    Add01Icon,
    ArrowUp02Icon,
    Attachment01Icon,
    Cancel01Icon,
    StopIcon,
  } from "@hugeicons/core-free-icons";
  import Button from "$shared/ui/Button";
  import Icon from "$shared/ui/Icon";
  import IconButton from "$shared/ui/IconButton";
  import Menu from "$shared/ui/Menu";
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
    placeholder,
    wideSend = false,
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
    placeholder?: string;
    /** The send button says what it does, for a first message that starts something. */
    wideSend?: boolean;
  } = $props();

  let text = $state(untrack(() => initial));
  let attachments = $state.raw<AttachmentV1[]>([]);
  let showingHandoff = $state(false);
  let attaching = $state(false);
  let sending = $state(false);
  let error = $state<AgentRefusalV1 | null>(null);
  const tab = $derived(tabs.activeTab());
  const full = $derived(attachments.length >= ATTACHMENT_LIMIT);
  const available = $derived(
    canSend &&
      !attaching &&
      !sending &&
      (allowEmpty || !!text.trim() || attachments.length > 0 || !!handoff),
  );
  const pageOpen = $derived(!!tab?.url && (tab.content ?? "web") === "web");
  const choices: readonly { kind: AttachmentV1["kind"]; label: () => string }[] = [
    { kind: "image", label: m.agent_attachment_image },
    { kind: "file", label: m.agent_attachment_file },
    { kind: "page", label: m.agent_attachment_page },
    { kind: "selection", label: m.agent_attachment_selection },
  ];

  async function attach(kind: AttachmentV1["kind"]) {
    if (attaching || sending || full) return;
    if (kind === "image" && !images) return;
    const page = kind === "page" || kind === "selection";
    const target = pageOpen ? (tab?.id ?? null) : null;
    if (page && !target) return;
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

{#snippet attachTrigger()}<Icon icon={Add01Icon} size={16} />{/snippet}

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
        <div class="chip handoff">
          <details bind:open={showingHandoff}>
            <summary
              >{handoff.kind === "text"
                ? m.agent_handoff_text()
                : m.agent_handoff_from({ provider: handoff.chip.provider.label })}</summary
            >
            {#if showingHandoff}
              <div class="handoff-body">
                <p>{handoff.kind === "text" ? handoff.text : handoff.chip.excerpt}</p>
                {#if handoff.kind === "result" && handoff.chip.files.length}
                  <ul>
                    {#each handoff.chip.files as file, index (index)}<li>{file}</li>{/each}
                  </ul>
                {/if}
                {#if handoff.kind === "result" && handoff.chip.diff}<Diff
                    diff={handoff.chip.diff}
                  />{/if}
              </div>
            {/if}
          </details>
          {#if handoff.kind === "result" && folder && folder !== handoff.chip.folder_display}
            <span class="note"
              >{m.agent_different_folder({ folder: handoff.chip.folder_display })}</span
            >
          {/if}
          <IconButton
            icon={Cancel01Icon}
            size={12}
            buttonSize={20}
            label={m.agent_handoff_remove()}
            disabled={sending}
            onclick={() => handoff && onremovehandoff?.(handoff)}
          />
        </div>
      {/if}
      {#each attachments as attachment (attachment.id)}
        <div class="chip">
          <Icon icon={Attachment01Icon} size={12} />
          <span class="label">{attachment.label}</span>
          <IconButton
            icon={Cancel01Icon}
            size={12}
            buttonSize={20}
            disabled={sending}
            label={m.agent_attachment_remove({ label: attachment.label })}
            onclick={() => (attachments = attachments.filter((item) => item.id !== attachment.id))}
          />
        </div>
      {/each}
    </div>
  {/if}
  <div class="grow" data-value={text}>
    <textarea
      rows="1"
      aria-label={m.agent_message()}
      placeholder={placeholder ??
        (provider ? m.agent_message_placeholder({ provider }) : undefined)}
      bind:this={focusEditor}
      value={initial}
      oninput={(event) => (text = event.currentTarget.value)}
      onkeydown={keydown}></textarea>
  </div>
  <div class="bar">
    <div class="attach">
      <Menu
        label={m.agent_attach()}
        disabled={sending || attaching || full}
        trigger={attachTrigger}
        triggerClass="attach-trigger"
        side="top"
        entries={choices
          .filter((choice) => choice.kind !== "image" || images)
          .map((choice) => ({
            kind: "item",
            id: choice.kind,
            label: choice.label(),
            disabled:
              full || ((choice.kind === "page" || choice.kind === "selection") && !pageOpen),
          }))}
        onselect={(kind) => void attach(kind as AttachmentV1["kind"])}
      />
    </div>
    {@render settings?.()}
    <div class="send">
      {#if oninterrupt}
        <IconButton
          icon={StopIcon}
          label={m.agent_stop_work()}
          shape="circle"
          buttonSize={30}
          size={14}
          class="stop"
          onclick={oninterrupt}
        />
      {/if}
      {#if wideSend}
        <Button type="submit" variant="primary" disabled={!available}>{sendLabel}</Button>
      {:else}
        <IconButton
          icon={ArrowUp02Icon}
          label={sendLabel}
          variant="solid"
          shape="circle"
          buttonSize={30}
          disabled={!available}
          onclick={() => void send()}
        />
      {/if}
    </div>
  </div>
  {#if error}<p class="error" role="alert">{refusalLabel(error)}</p>{/if}
  {#if full}<p class="limit">{m.agent_attachment_limit()}</p>{/if}
</form>

<style>
  .composer {
    display: grid;
    gap: 2px;
    padding: 6px;
    border-radius: var(--radius-panel);
    background: var(--color-field);
    box-shadow: var(--shadow-field);
    transition: box-shadow var(--motion-fast) var(--ease-out);
  }

  .composer:focus-within {
    box-shadow: var(--shadow-field-focus);
  }

  .grow {
    display: grid;
    min-inline-size: 0;
  }

  .grow::after,
  textarea {
    grid-area: 1 / 1;
    min-inline-size: 0;
    min-block-size: 24px;
    max-block-size: calc(12 * 1.5em + 16px);
    padding: 8px 10px 4px;
    border: 0;
    font: inherit;
    font-size: var(--text-reading);
    line-height: 1.5;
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

  textarea::placeholder {
    color: var(--color-faint);
  }

  .chips,
  .chip,
  .bar,
  .send {
    display: flex;
    align-items: center;
  }

  .chips {
    flex-wrap: wrap;
    gap: 6px;
    padding: 4px 4px 0;
  }

  .chip {
    gap: 6px;
    max-inline-size: 100%;
    min-block-size: 26px;
    padding-inline: 10px 3px;
    border-radius: var(--radius-capsule);
    background: var(--color-fill);
    color: var(--color-label-secondary);
    font-size: var(--text-label);
  }

  .label {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .handoff {
    flex-wrap: wrap;
  }

  .handoff summary {
    cursor: default;
    list-style: none;
  }

  .handoff summary::-webkit-details-marker {
    display: none;
  }

  .handoff-body {
    display: grid;
    gap: 6px;
    max-block-size: 200px;
    padding-block: 6px;
    overflow: auto;
    overflow-wrap: anywhere;
    user-select: text;
  }

  .handoff-body p,
  .handoff-body ul {
    margin: 0;
  }

  .note,
  .limit {
    color: var(--color-muted);
    font-size: var(--text-caption);
  }

  .bar {
    gap: 2px;
    min-inline-size: 0;
  }

  .attach :global(.attach-trigger) {
    display: grid;
    inline-size: 30px;
    block-size: 30px;
    padding: 0;
    border: 0;
    border-radius: 50%;
    background: transparent;
    color: var(--color-muted);
    place-items: center;
  }

  .attach :global(.attach-trigger:disabled) {
    opacity: 0.4;
  }

  .attach :global(.attach-trigger:not(:disabled):hover),
  .attach :global(.attach-trigger[data-state="open"]) {
    background: var(--color-fill-hover);
    color: var(--color-text);
  }

  .attach :global(.attach-trigger:focus-visible) {
    outline: 2px solid var(--color-ring);
    outline-offset: 0;
  }

  .send {
    gap: 6px;
    margin-inline-start: auto;
  }

  .send :global(.stop) {
    background: var(--color-fill-strong);
    color: var(--color-text);
  }

  .error,
  .limit {
    margin: 2px 10px 4px;
  }

  .error {
    color: var(--color-danger);
    font-size: var(--text-label);
  }

  @media (prefers-reduced-motion: reduce) {
    .composer {
      transition: none;
    }
  }
</style>
