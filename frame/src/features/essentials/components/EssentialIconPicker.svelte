<script lang="ts">
  import * as m from "$shared/i18n/messages";
  import type { SpaceIconView } from "$shared/ipc/bindings";
  import { SPACE_SYMBOLS, emojiOf } from "$shared/lib/space-symbols";
  import { tabs } from "$domain/tabs";
  import { holdChromeModal } from "$domain/surface";
  import Icon from "$shared/ui/Icon";
  import { UnavailableIcon } from "@hugeicons/core-free-icons";
  import { untrack } from "svelte";

  let {
    id,
    title,
    current,
    onclose,
  }: {
    id: string;
    title: string;
    current: SpaceIconView | null;
    onclose: () => void;
  } = $props();

  // Work locally so typing an emoji does not send a command on each key.
  let icon = $state<SpaceIconView | null>(untrack(() => current));
  let emoji = $state(untrack(() => (current?.kind === "emoji" ? current.text : "")));
  let pending = $state(false);
  let open = $state(true);
  let emojiInvalid = $state(false);
  let saveFailed = $state(false);
  let dialog = $state<HTMLDialogElement>();
  let field = $state<HTMLInputElement>();
  let opener: HTMLElement | null = null;
  const uid = $props.id();

  // Native pages must leave the screen while this browser-owned modal is open.
  $effect(() => holdChromeModal());

  // The platform modal makes the background inert and keeps Tab within the
  // sheet. Escape follows the same controlled close path as Cancel.
  $effect(() => {
    if (!dialog) return;
    if (open && !dialog.open) {
      opener = document.activeElement instanceof HTMLElement ? document.activeElement : null;
      dialog.showModal();
      field?.focus({ preventScroll: true });
    } else if (!open && dialog.open) dialog.close();
  });

  function closed() {
    if (opener?.isConnected) opener.focus({ preventScroll: true });
    opener = null;
    onclose();
  }

  function requestClose() {
    if (!pending) open = false;
  }

  const FOCUSABLE =
    'a[href], button:not([disabled]), input:not([disabled]), select:not([disabled]), textarea:not([disabled]), summary, [tabindex]:not([tabindex="-1"])';
  // Match the frame's modal keyboard behavior, including WebKit configurations
  // where its own Tab navigation skips buttons.
  function contain(event: KeyboardEvent) {
    if (!open || event.key !== "Tab" || !dialog) return;
    const stops = [...dialog.querySelectorAll<HTMLElement>(FOCUSABLE)].filter(
      (element) => element.offsetParent !== null,
    );
    event.preventDefault();
    if (!stops.length) return;
    const at = stops.indexOf(document.activeElement as HTMLElement);
    const step = event.shiftKey ? -1 : 1;
    const next = at < 0 ? (event.shiftKey ? stops.length - 1 : 0) : at + step;
    stops[(next + stops.length) % stops.length]!.focus({ preventScroll: true });
  }

  function choose(next: SpaceIconView | null) {
    icon = next;
    saveFailed = false;
    if (next?.kind !== "emoji") {
      emoji = "";
      emojiInvalid = false;
    }
  }

  function typeEmoji(text: string) {
    emoji = text;
    saveFailed = false;
    const found = emojiOf(text);
    emojiInvalid = text.trim().length > 0 && found === null;
    // Never leave a previous emoji armed after the field is cleared or no
    // longer contains something the native validator can accept.
    icon = found ? { kind: "emoji", text: found } : null;
  }

  async function done() {
    if (pending || emojiInvalid) return;
    pending = true;
    saveFailed = false;
    try {
      const result = await tabs.setCustomIcon(id, icon);
      if (result.outcome === "applied" || result.outcome === "no_op") open = false;
      else saveFailed = true;
    } catch {
      saveFailed = true;
    } finally {
      pending = false;
    }
  }
</script>

<!--
  The same marks Spaces offer, in a small sheet above the dock. The page's
  title stays in the tile's tooltip and accessible name: this is only what
  the tile draws.
-->
<svelte:window onkeydowncapture={contain} />

<dialog
  bind:this={dialog}
  class="icon-picker settings-modal"
  aria-modal="true"
  aria-labelledby={`${uid}-title`}
  onclose={closed}
  oncancel={(event) => {
    event.preventDefault();
    requestClose();
  }}
>
  <form
    aria-busy={pending || undefined}
    onsubmit={(event) => {
      event.preventDefault();
      void done();
    }}
  >
    <header>
      <h2 id={`${uid}-title`}>{m.essential_icon_title()}</h2>
      <p>{title}</p>
    </header>
    <div class="group" role="radiogroup" aria-label={m.space_icon()}>
      <input
        bind:this={field}
        class="emoji-field"
        value={emoji}
        oninput={(event) => typeEmoji(event.currentTarget.value)}
        placeholder={m.space_emoji_placeholder()}
        aria-label={m.space_emoji_placeholder()}
        aria-invalid={emojiInvalid}
        aria-describedby={emojiInvalid
          ? `${uid}-invalid`
          : saveFailed
            ? `${uid}-failed`
            : undefined}
        disabled={pending}
        maxlength={16}
        autocomplete="off"
        spellcheck="false"
      />
      <div class="symbols">
        <button
          type="button"
          role="radio"
          class="symbol symbol-none"
          aria-checked={icon === null}
          aria-label={m.space_icon_none()}
          title={m.space_icon_none()}
          disabled={pending}
          onclick={() => choose(null)}><Icon icon={UnavailableIcon} size={15} /></button
        >
        {#each SPACE_SYMBOLS as symbol, index (index)}
          <button
            type="button"
            role="radio"
            class="symbol"
            aria-checked={icon?.kind === "symbol" && icon.index === index}
            aria-label={m.space_symbol({ index: String(index + 1) })}
            title={m.space_symbol({ index: String(index + 1) })}
            disabled={pending}
            onclick={() => choose({ kind: "symbol", index })}
            ><Icon icon={symbol} size={15} /></button
          >
        {/each}
      </div>
    </div>
    {#if emojiInvalid}<p class="error" id={`${uid}-invalid`} role="alert">
        {m.essential_icon_invalid()}
      </p>{:else if saveFailed}<p class="error" id={`${uid}-failed`} role="alert">
        {m.essential_icon_save_failed()}
      </p>{/if}
    <footer>
      <button type="button" class="cancel" disabled={pending} onclick={requestClose}
        >{m.action_cancel()}</button
      >
      <button type="submit" class="save" disabled={pending || emojiInvalid}>{m.space_done()}</button
      >
    </footer>
  </form>
</dialog>

<style>
  .icon-picker {
    position: fixed;
    inset-block: auto 84px;
    inset-inline: 50% auto;
    inline-size: min(340px, calc(100% - 32px));
    max-block-size: calc(100vh - 116px);
    box-sizing: border-box;
    margin: 0;
    padding: 14px;
    overflow-y: auto;
    transform: translateX(-50%);
    border: 1px solid var(--color-border);
    border-radius: var(--radius-panel);
    background: var(--color-surface);
    box-shadow: var(--shadow-sheet);
    color: var(--color-text);
  }

  h2 {
    margin: 0;
    font-size: var(--text-label);
    font-weight: 600;
  }

  header p {
    margin: 2px 0 10px;
    overflow: hidden;
    color: var(--color-muted);
    font-size: var(--text-caption);
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .emoji-field {
    box-sizing: border-box;
    inline-size: 100%;
    margin-block-end: 8px;
    padding: 6px 8px;
    border: 1px solid var(--color-border);
    border-radius: var(--radius-control);
    background: transparent;
    color: inherit;
    font: inherit;
  }

  .emoji-field[aria-invalid="true"] {
    border-color: var(--color-danger);
  }

  .symbols {
    display: grid;
    grid-template-columns: repeat(7, 1fr);
    gap: 4px;
  }

  .symbol {
    display: grid;
    aspect-ratio: 1;
    place-items: center;
    border: 1px solid transparent;
    border-radius: var(--radius-control);
    background: transparent;
    color: var(--color-muted);
    cursor: default;
  }

  .symbol:hover:not(:disabled) {
    background: var(--row-hover);
  }

  .symbol[aria-checked="true"] {
    border-color: var(--color-border-strong);
    background: var(--color-fill-active);
    color: var(--color-text);
  }

  .error {
    margin: 10px 0 0;
    color: var(--color-danger);
    font-size: var(--text-caption);
  }

  footer {
    display: flex;
    justify-content: flex-end;
    gap: 8px;
    margin-block-start: 12px;
  }

  footer button {
    padding: 5px 12px;
    border: 1px solid var(--color-border);
    border-radius: var(--radius-control);
    background: transparent;
    color: inherit;
    cursor: default;
    font: inherit;
  }

  footer button:disabled {
    opacity: 0.5;
  }

  footer .save {
    border-color: var(--color-lit);
    background: var(--color-lit);
    color: var(--color-on-lit);
  }
</style>
