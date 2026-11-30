<script module lang="ts">
  // Task mode loads as one piece: the line, its reading and the state they share.
  export { default as Reading } from "./CaptureReading.svelte";
  export { CaptureLine } from "../lib/capture-line.svelte";
</script>

<script lang="ts">
  import { onMount, tick } from "svelte";
  import * as m from "$shared/i18n/messages";
  import { IS_MAC } from "$shared/platform";
  import type { CaptureLine as LineState } from "../lib/capture-line.svelte";
  import { captureKey } from "../lib/keys";
  import TokenText from "$shared/ui/TokenText";

  let {
    line,
    ids,
    size = "launcher",
    closes = false,
    focusKey,
    onclose,
    oncommitted,
  }: {
    line: LineState;
    /** Element ids the line points assistive technology at. */
    ids: { reading: string; list: string; option: (index: number) => string; notes: string };
    size?: "launcher" | "compact";
    /** Esc puts the host away rather than clearing the words. */
    closes?: boolean;
    /** Each new value takes the keyboard back to the line. */
    focusKey?: unknown;
    onclose?: () => void;
    oncommitted?: (keep: boolean) => void;
  } = $props();

  let input = $state<HTMLInputElement>();
  let scroll = $state(0);
  let composing = $state(false);
  let picking = $derived(line.ambiguity !== null);

  function follow() {
    scroll = input?.scrollLeft ?? 0;
  }

  async function caretTo(at: number | null) {
    if (at === null) return;
    await tick();
    input?.setSelectionRange(at, at);
    follow();
  }

  async function commit(keep: boolean) {
    if (await line.commit()) oncommitted?.(keep);
  }

  async function keydown(event: KeyboardEvent) {
    const element = input;
    if (!element || composing) return;
    const caret = element.selectionStart === element.selectionEnd ? element.selectionStart : null;
    const action = captureKey(event, {
      tokenAtCaret: caret !== null && line.tokenAt(caret),
      picking,
      closes,
      mac: IS_MAC,
    });
    if (!action) return;
    event.preventDefault();
    event.stopPropagation();
    switch (action.kind) {
      case "commit":
        return commit(action.keep);
      case "notes":
        line.openNotes();
        await tick();
        document.getElementById(ids.notes)?.focus();
        return;
      case "close":
        if (closes) onclose?.();
        else if (line.text) line.set("");
        else onclose?.();
        return;
      case "untoken":
        return caretTo(line.untoken(caret!));
      case "move":
        return line.move(action.by);
      case "pick":
        return caretTo(line.choose());
      case "dismiss-picker":
        return line.closePicker();
    }
  }

  $effect(() => {
    void focusKey;
    void tick().then(() => input?.focus());
  });

  onMount(() => {
    const refocus = () => {
      if (closes) input?.focus();
    };
    window.addEventListener("focus", refocus);
    return () => window.removeEventListener("focus", refocus);
  });
</script>

<div class="line" data-size={size} data-saving={line.saving}>
  <div class="layer" aria-hidden="true">
    <TokenText text={line.text} spans={line.spans} priority={line.reading?.priority} x={scroll} />
  </div>
  <input
    bind:this={input}
    value={line.text}
    readonly={line.saving}
    aria-busy={line.saving}
    aria-label={m.capture_line_label()}
    aria-describedby={ids.reading}
    placeholder={m.capture_placeholder()}
    role="combobox"
    aria-autocomplete="none"
    aria-haspopup="listbox"
    aria-expanded={picking}
    aria-controls={ids.list}
    aria-activedescendant={picking ? ids.option(line.aim) : undefined}
    maxlength={2000}
    autocomplete="off"
    autocapitalize="sentences"
    spellcheck={false}
    oninput={(event) => {
      line.set(event.currentTarget.value);
      follow();
    }}
    onscroll={follow}
    onselect={follow}
    onkeyup={follow}
    onkeydown={keydown}
    oncompositionstart={() => (composing = true)}
    oncompositionend={(event) => {
      composing = false;
      line.set(event.currentTarget.value);
    }}
  />
</div>

<style>
  .line {
    position: relative;
    display: grid;
    flex: 1;
    min-width: 0;
    height: 100%;
    font-size: var(--line-size);
    letter-spacing: var(--line-tracking);
  }

  .line[data-size="launcher"] {
    --line-size: 21px;
    --line-tracking: -0.016em;
  }

  .line[data-size="compact"] {
    --line-size: var(--text-body);
    --line-tracking: -0.006em;
  }

  /* The layer and the field share one box and one font, so a token's plate
     sits exactly under the words the field draws. */
  .layer,
  input {
    grid-area: 1 / 1;
    box-sizing: border-box;
    min-width: 0;
    margin: 0;
    padding: 0;
    border: 0;
    font: inherit;
    letter-spacing: inherit;
    white-space: pre;
  }

  .layer {
    display: flex;
    align-items: center;
    overflow: hidden;
    pointer-events: none;
    color: transparent;
  }

  input {
    position: relative;
    height: 100%;
    background: transparent;
    color: var(--color-text);
    caret-color: var(--color-text);
    outline: none;
    user-select: text;
  }

  input::placeholder {
    color: var(--color-faint);
    opacity: 1;
  }

  input::selection {
    background: var(--color-fill-strong);
  }

  .line[data-saving="true"] input {
    color: var(--color-muted);
  }
</style>
