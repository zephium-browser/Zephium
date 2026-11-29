<script lang="ts">
  import { onMount, untrack } from "svelte";
  import { fade } from "svelte/transition";
  import { reducedMotion } from "$shared/lib/motion";
  import { isComposing } from "$shared/lib/keyboard";
  import { IS_MAC } from "$shared/platform";
  import { Cancel01Icon, Mic01Icon, PlusSignIcon } from "@hugeicons/core-free-icons";
  import * as m from "$shared/i18n/messages";
  import Icon from "$shared/ui/Icon";
  import IconButton from "$shared/ui/IconButton";
  import { VoiceTake } from "$domain/voice";
  import type { DeskComposer } from "$domain/work-environment";
  import ResultList from "./ResultList.svelte";
  import EngineMenu from "./EngineMenu.svelte";
  import { createSearchSurface } from "../lib/search-surface.svelte";
  import { parkCaret } from "$shared/lib/parked-caret";
  import type { OperationDisposition } from "$shared/ipc/bindings";
  import type { HomeField } from "$domain/home";

  /** What the desk tells its field: the switch's side, and whether there is one. */
  type DeskAsk = {
    readonly agent: boolean;
    readonly offered: boolean;
    set: (mode: "search" | "agent") => void;
    open: (on: boolean) => void;
  };

  let {
    tabId,
    loadMenu,
    onsettings,
    onactive,
    home,
    watchDesk,
    onleave,
    onready,
    desk = null,
    agentFocus = 0,
    dictation = 0,
    opens = "down",
  }: {
    onsettings?: () => void;
    tabId: string | null;
    loadMenu?: () => Promise<typeof import("$shared/ui/Menu")>;
    /** Whether a query is in the field, so the page can make room for it. */
    onactive?: (active: boolean) => void;
    /** Set while Home is on: what Home holds for the words typed, once Home is drawn. */
    home?: () => HomeField | null;
    watchDesk?: () => (disposition: OperationDisposition | null) => boolean;
    /** ArrowDown with no list open: the keyboard goes on to the page below. */
    onleave?: () => void;
    /** Hands the page a way to put the keyboard here, or to ask words again. */
    onready?: (field: { focus: () => void; ask: (text: string) => void }) => void;
    /** Which way the suggestions open: up from a field at the window's foot. */
    opens?: "down" | "up";
    /**
     * Set on the desk: its switch between a search and the agent, and the
     * agent's composer, which takes the words on Enter while the switch is on
     * Agent and on ⌘Enter always.
     */
    desk?: { ask: DeskAsk; composer: DeskComposer | null } | null;
    agentFocus?: number;
    dictation?: number;
  } = $props();
  const homed = untrack(() => !!home);

  // The search session is bound to one blank tab for the life of this
  // component; Shell keys the surface on the active tab, so a change is a
  // remount, never a reassignment underneath a live session.
  const surface = createSearchSurface({
    tabId: untrack(() => tabId),
    destinations: [],
    onTool: () => {},
    watchDesk: () => watchDesk?.(),
    home: homed
      ? {
          suggest: (query) => home?.()?.suggest(query) ?? [],
          run: (suggestion) => home?.()?.run(suggestion),
        }
      : undefined,
  });

  /** The desk offers an agent: the field has its dock, and grows with its lines. */
  let docked = $derived(!!desk?.ask.offered);
  let onDesk = $derived(!!desk);
  let asking = $derived(docked && !!desk?.ask.agent);
  let composer = $derived(desk?.composer ?? null);
  let said = $derived(composer?.text ?? "");
  let refusal = $state<string | null>(null);
  let sending = $state(false);
  let was = false;
  $effect.pre(() => {
    const now = asking;
    const to = composer;
    if (now && !to) return;
    untrack(() => {
      if (now === was) return;
      was = now;
      refusal = null;
      if (now && surface.query) {
        if (to && !to.text) to.change(surface.query);
        surface.changed("");
      }
    });
  });
  let focusedAgent = untrack(() => agentFocus);
  let dictated = untrack(() => dictation);
  $effect(() => {
    if (agentFocus !== focusedAgent) {
      focusedAgent = agentFocus;
      input?.focus();
      input?.setSelectionRange(input.value.length, input.value.length);
    }
    if (dictation !== dictated) {
      dictated = dictation;
      untrack(dictate);
    }
  });
  async function send() {
    const to = composer;
    if (!to || sending || to.busy || !to.text.trim()) return;
    sending = true;
    refusal = null;
    try {
      const result = await to.submit();
      if (composer === to) refusal = result;
    } catch {
      if (composer === to) refusal = m.work_request_failed();
    } finally {
      sending = false;
    }
  }
  /** ⌘Enter (Ctrl+Enter): the words go to the agent whatever the switch says. */
  function toAgent() {
    const words = surface.query;
    if (!asking) {
      if (words.trim() && composer) {
        composer.change(words);
        surface.changed("");
      }
      desk?.ask.set("agent");
    }
    void send();
  }

  let input = $state<HTMLTextAreaElement>();
  let root: HTMLDivElement;
  let list = $state<HTMLElement>();
  let content = $state<HTMLElement>();
  let contentHeight = $state(0);
  /** Height is only animated once a first measurement exists, so the sheet
   *  does not grow out of nothing when it opens. */
  let measured = $state(false);
  // The sheet drops into whatever is below the field and never past it.
  let available = $state(420);

  let active = $derived(surface.query.trim().length > 0);
  let focused = $state(false);
  // A parked caret stands in for the focus, so the field keeps its awake look.
  let parked = $state(false);
  let value = $derived(asking ? said : surface.query);

  /** In use: the dock is open into its strip until the person goes elsewhere or presses Escape. */
  let engaged = $state(false);
  let folded = $state(false);
  let attachOpen = $state(false);
  let attachTrigger = $state<HTMLButtonElement>();
  let attachPanel = $state<HTMLElement>();
  const searchVoice = new VoiceTake((words) => {
    changed([surface.query.trimEnd(), words].filter(Boolean).join(" ").slice(0, 2048));
    input?.focus();
  });
  const voiceTaking = $derived(searchVoice.phase !== "idle" && searchVoice.phase !== "failed");
  let strip = $derived(
    onDesk && (engaged || !!value.trim() || attachOpen || voiceTaking) && !folded,
  );

  function dictate() {
    if (asking) composer?.dictate();
    else if (searchVoice.active) searchVoice.stop();
    else void searchVoice.start();
  }

  function closeAttach(restore = true) {
    attachOpen = false;
    if (restore) attachTrigger?.focus();
  }

  function toggleAttach() {
    if (attachOpen) return closeAttach();
    if (!docked || !composer?.attach || composer.disabled) return;
    searchVoice.cancel();
    desk?.ask.set("agent");
    attachOpen = true;
    folded = false;
  }

  $effect(() => {
    const panel = attachPanel;
    if (!panel) return;
    panel.querySelector<HTMLElement>("button:not(:disabled), input, [tabindex='0']")?.focus();
    const outside = (event: PointerEvent) => {
      if (
        event.target instanceof Node &&
        !panel.contains(event.target) &&
        !attachTrigger?.contains(event.target)
      )
        closeAttach(false);
    };
    const escape = (event: KeyboardEvent) => {
      if (event.defaultPrevented || event.key !== "Escape" || isComposing(event)) return;
      event.preventDefault();
      closeAttach();
    };
    document.addEventListener("pointerdown", outside, true);
    window.addEventListener("keydown", escape);
    return () => {
      document.removeEventListener("pointerdown", outside, true);
      window.removeEventListener("keydown", escape);
    };
  });

  $effect(() => {
    if (!asking || !composer?.attach || composer.disabled) attachOpen = false;
    if (asking) untrack(() => searchVoice.cancel());
  });
  $effect(() => {
    const ask = desk?.ask;
    const on = strip;
    untrack(() => ask?.open(on));
  });
  $effect(() => () => untrack(() => desk)?.ask.open(false));

  /** A line of the field, and the most it grows to before it scrolls. */
  const LINE = 22;
  const LINES = 6;
  const PAD = 15;
  function fit() {
    const field = input;
    if (!field) return;
    field.style.blockSize = "auto";
    const cap = (onDesk ? LINES : 1) * LINE + PAD * 2;
    field.style.blockSize = `${Math.min(field.scrollHeight, cap)}px`;
    field.style.overflowY = field.scrollHeight > cap ? "auto" : "hidden";
  }
  $effect(() => {
    void value;
    void onDesk;
    untrack(fit);
  });

  function picked(next: string | null) {
    if (next !== null) surface.changed(next);
    const field = input;
    if (!field) return;
    field.focus();
    if (next !== null) {
      field.value = next;
      field.setSelectionRange(next.length, next.length);
    }
  }
  let visible = $derived(
    !asking &&
      surface.open &&
      active &&
      (surface.rows.length > 0 || surface.empty || surface.failed || surface.error !== "none"),
  );

  $effect(() => {
    surface.setList(list);
  });
  $effect(() => {
    const report = onactive;
    const now = active;
    untrack(() => report?.(now));
  });
  $effect(() => () => untrack(() => onactive)?.(false));
  $effect(() => {
    // Reading the completion is what makes this run on each settled answer.
    void surface.query;
    surface.applyCompletion(input);
  });
  $effect(() => {
    const element = content;
    if (!element) {
      measured = false;
      return;
    }
    // Sizing the sheet to its content turns a result arriving into a single
    // settling movement rather than a jump.
    const observer = new ResizeObserver(([entry]) => {
      // Border box, because the padding is part of what the sheet must be
      // tall enough to show; a content-box measurement leaves a scrollbar.
      contentHeight = entry!.borderBoxSize[0]!.blockSize;
      requestAnimationFrame(() => (measured = true));
    });
    observer.observe(element);
    return () => observer.disconnect();
  });

  /** The room above a field that opens up keeps clear of the window's top band. */
  const TOP_BAND = 56;
  function measure() {
    const box = root.getBoundingClientRect();
    const room = opens === "up" ? box.top - TOP_BAND : window.innerHeight - box.bottom - 32;
    available = Math.max(160, Math.min(520, room));
  }
  $effect(() => {
    void opens;
    untrack(measure);
  });

  const primary = (event: KeyboardEvent) =>
    IS_MAC ? event.metaKey && !event.ctrlKey : event.ctrlKey && !event.metaKey;
  /** An arrow that moves between the field's own lines is the field's. */
  function inLines(event: KeyboardEvent) {
    const field = input;
    if (!field?.value.includes("\n")) return false;
    const at = field.selectionStart;
    return event.key === "ArrowDown"
      ? field.value.indexOf("\n", at) !== -1
      : field.value.lastIndexOf("\n", at - 1) !== -1;
  }

  function escape(event: KeyboardEvent) {
    // Only a list or words in the field are put away first; an empty field goes on.
    if (attachOpen) {
      event.preventDefault();
      closeAttach();
    } else if (searchVoice.phase !== "idle") {
      event.preventDefault();
      searchVoice.cancel();
    } else if (onDesk && value) {
      event.preventDefault();
      changed("");
      if (!asking) surface.dismiss();
    } else if (!onDesk && (visible || surface.query) && surface.dismiss()) event.preventDefault();
    else if (onDesk) {
      folded = true;
      event.preventDefault();
      // Focus first releases a parked caret, so letting go leaves no caret behind.
      input?.focus();
      input?.blur();
    }
  }

  function keydown(event: KeyboardEvent) {
    // See LauncherPanel: WebKit's committing keydown arrives after compositionend.
    if (surface.composing || isComposing(event)) return;
    if (event.key === "Escape") return escape(event);
    if (event.key === "Enter") {
      if (event.shiftKey && !event.altKey && !primary(event)) {
        // A new line where the field grows; a single-line field keeps one.
        if (!onDesk) event.preventDefault();
        return;
      }
      event.preventDefault();
      if (docked && primary(event) && composer && !composer.disabled) toAgent();
      else if (asking) void send();
      // ⌘Enter (Ctrl+Enter) with no agent is a plain search: its results page, never a map.
      else surface.submit(false, homed && (event.metaKey || event.ctrlKey));
      return;
    }
    if ((event.key === "ArrowDown" || event.key === "ArrowUp") && inLines(event)) return;
    if (asking) {
      if (event.key === "ArrowDown" && onleave) {
        event.preventDefault();
        onleave();
      }
      return;
    }
    if (event.key === "Backspace" && surface.backspace()) {
      event.preventDefault();
    } else if (event.key === "ArrowDown" && !visible && onleave) {
      event.preventDefault();
      onleave();
    } else if (event.key === "ArrowDown" || event.key === "ArrowUp") {
      event.preventDefault();
      void surface.move(event.key === "ArrowDown" ? 1 : -1);
    }
  }

  function changed(next: string) {
    folded = false;
    if (asking) {
      composer?.change(next);
      refusal = null;
    } else surface.changed(next);
    fit();
  }

  /** The desk's switch, and floating panels the strip opens, keep it open. */
  const FLOATING =
    '[data-field-dock], [data-popover-content], [data-menu-content], [role="menu"], [role="dialog"], [role="listbox"]';
  const away = (target: EventTarget | null) =>
    target instanceof Element && !root.contains(target) && !target.closest(FLOATING);

  onMount(() => {
    const engage = (event: Event) => {
      if (root.contains(event.target as Node)) {
        engaged = true;
        folded = false;
      } else if (away(event.target)) engaged = false;
    };
    const leave = (event: Event) => {
      if (away(event.target)) engaged = false;
    };
    document.addEventListener("focusin", engage);
    document.addEventListener("pointerdown", leave, true);
    // The lazy field can arrive after the person has already opened a menu.
    if (
      !document.activeElement?.closest(
        '[role="menu"], [aria-haspopup="menu"][aria-expanded="true"]',
      )
    )
      input?.focus();
    onready?.({
      focus: () => input?.focus(),
      ask: (text) => {
        surface.ask(text);
        input?.focus();
      },
    });
    measure();
    const resized = () => {
      measure();
      fit();
    };
    window.addEventListener("resize", resized);
    const stop = surface.mount();
    const unpark = input ? parkCaret(input, (next) => (parked = next)) : () => {};
    return () => {
      document.removeEventListener("focusin", engage);
      document.removeEventListener("pointerdown", leave, true);
      window.removeEventListener("resize", resized);
      unpark();
      searchVoice.dispose();
      stop();
    };
  });
  const uid = $props.id();
</script>

<div
  bind:this={root}
  class="dock"
  data-shortcut={surface.activeShortcut?.id}
  data-active={active}
  data-open={visible}
  data-opens={opens}
  data-docked={onDesk}
  style:--available={`${available}px`}
  onfocusout={(event) => {
    if (event.relatedTarget instanceof Node && root.contains(event.relatedTarget)) return;
    surface.blurred();
  }}
>
  {#if asking && composer?.chips}
    <div class="chips">{@render composer.chips()}</div>
  {/if}
  <div class="bar" role="search" data-glass-text>
    <label class="sr-only" for={uid}
      >{asking
        ? m.desk_agent_ask()
        : surface.activeShortcut
          ? m.search_shortcut_label({ name: surface.activeShortcut.name })
          : m.search_web()}</label
    >
    <span class="lead">
      {#if onDesk}
        <button
          bind:this={attachTrigger}
          type="button"
          class="attach"
          aria-label={m.desk_attach()}
          title={m.desk_attach()}
          aria-haspopup="dialog"
          aria-expanded={attachOpen}
          aria-disabled={!docked || !composer?.attach || composer.disabled}
          onclick={toggleAttach}><Icon icon={PlusSignIcon} size={16} /></button
        >
      {:else}
        <EngineMenu
          query={surface.query}
          awake={focused || parked || active}
          {loadMenu}
          {onsettings}
          onpick={picked}
        />
      {/if}
    </span>
    <textarea
      id={uid}
      bind:this={input}
      rows="1"
      wrap={onDesk ? "soft" : "off"}
      {value}
      placeholder={asking ? (composer?.placeholder ?? m.desk_ask_new()) : m.search_web_short()}
      role="combobox"
      aria-controls="newtab-search-results"
      aria-expanded={visible}
      aria-autocomplete={asking ? "none" : "both"}
      aria-activedescendant={visible && surface.selectedIndex >= 0
        ? `newtab-search-results-option-${surface.selectedIndex}`
        : undefined}
      aria-keyshortcuts={docked
        ? IS_MAC
          ? "Meta+Enter Meta+/"
          : "Control+Enter Control+/"
        : undefined}
      maxlength={asking ? 8192 : 2048}
      readonly={asking && !composer}
      autocomplete="off"
      spellcheck={asking}
      autocapitalize="off"
      oninput={(event) => changed(event.currentTarget.value)}
      onkeydown={keydown}
      onfocus={() => {
        focused = true;
        measure();
        if (!asking) surface.focused();
      }}
      onblur={() => (focused = false)}
      oncompositionstart={() => {
        if (!asking) surface.compositionStart();
      }}
      oncompositionend={(event) => {
        const text = event.currentTarget.value;
        if (asking) changed(text);
        else surface.compositionEnd(text);
      }}></textarea>
    {#if value}
      <span class="clear">
        <IconButton
          icon={Cancel01Icon}
          label={m.panel_clear_search()}
          onclick={() => {
            changed("");
            input?.focus();
          }}
        />
      </span>
    {/if}
  </div>

  {#if onDesk}
    <div
      class="strip"
      role="group"
      aria-label={m.desk_field_strip()}
      data-open={strip}
      inert={!strip}
    >
      <div class="side start">
        {#if asking}{@render composer?.model?.()}{:else}
          <EngineMenu query={surface.query} awake chip {loadMenu} {onsettings} onpick={picked} />
        {/if}
      </div>
      <div class="side end">
        <IconButton
          icon={Mic01Icon}
          label={!asking && voiceTaking ? m.voice_stop() : m.voice_start()}
          active={!asking && voiceTaking}
          disabled={asking && (!composer || composer.disabled)}
          onclick={dictate}
        />
      </div>
    </div>
    {#if attachOpen && composer?.attach}
      <div bind:this={attachPanel} class="attach-panel" role="dialog" aria-label={m.desk_attach()}>
        {@render composer.attach(closeAttach)}
      </div>
    {/if}
    {#if !asking && searchVoice.phase !== "idle"}
      <p class="refusal" role="status">
        {searchVoice.phase === "failed"
          ? m.voice_problem_unavailable()
          : searchVoice.phase === "transcribing"
            ? m.voice_transcribing()
            : searchVoice.partial || m.voice_listening()}
      </p>
    {/if}
  {/if}
  {#if asking && refusal}
    <p class="refusal" role="status">{refusal}</p>
  {/if}

  {#if visible}
    <div
      class="sheet"
      data-measured={measured}
      style:block-size={contentHeight ? `min(${contentHeight}px, var(--available))` : undefined}
      out:fade={{ duration: reducedMotion() ? 0 : 120 }}
    >
      <div class="scroll">
        <div class="content" bind:this={content}>
          {#if surface.failed || surface.error !== "none"}
            <div class="failure" role="alert">
              {surface.error === "too_long" ? m.panel_query_too_long() : m.panel_action_failed()}
              <button type="button" onclick={surface.retry}>{m.panel_retry()}</button>
            </div>
          {/if}
          {#if surface.empty}<p class="empty">{m.panel_no_results()}</p>{/if}
          <ResultList
            rows={surface.rows}
            selected={surface.selectedId}
            query={surface.answered}
            listId="newtab-search-results"
            busy={surface.pending}
            variant="launcher"
            bind:ref={list}
            onhover={surface.hover}
            onrun={(row, meta) => surface.activate(row, meta, homed && meta)}
          />
        </div>
      </div>
    </div>
  {/if}
</div>

<style>
  /* The field fills the notch, centred in it with a little glass all round. */
  .dock {
    position: relative;
    display: flex;
    align-items: center;
    block-size: 100%;
    padding-block: 3px;
    text-align: start;
  }

  /* On the desk the notch follows the field down as it grows. */
  .dock[data-docked="true"] {
    flex-direction: column;
    align-items: stretch;
    block-size: auto;
    padding-block: 0;
  }

  /* The notch is the field's shape and material, so the field inside it is
     only its words. */
  .bar {
    position: relative;
    display: flex;
    align-items: flex-start;
    gap: 11px;
    box-sizing: border-box;
    inline-size: 100%;
    min-block-size: 44px;
    padding-inline: 18px;
    color: var(--color-faint);
  }

  .bar:focus-within {
    color: var(--color-muted);
  }

  .dock[data-docked="true"] .bar {
    min-block-size: 52px;
  }

  .lead {
    display: grid;
    flex: none;
    place-items: center;
    min-inline-size: 18px;
    block-size: 44px;
  }

  .dock[data-docked="true"] .lead {
    block-size: 52px;
  }

  textarea {
    flex: 1;
    box-sizing: border-box;
    min-inline-size: 0;
    block-size: 44px;
    margin: 0;
    padding: 11px 0;
    border: 0;
    outline: none;
    overflow: hidden;
    background: transparent;
    color: var(--color-text);
    font: inherit;
    font-size: 15px;
    line-height: 22px;
    letter-spacing: -0.008em;
    resize: none;
    scrollbar-width: thin;
    /* stylelint-disable-next-line property-no-vendor-prefix */
    -webkit-user-select: text;
    user-select: text;
  }

  .dock[data-docked="true"] textarea {
    padding-block: 15px;
  }

  .dock[data-docked="false"] textarea {
    white-space: pre;
  }

  textarea::placeholder {
    color: var(--color-faint);
  }

  /* The dock's strip: what goes with the request either side of the desk's
     switch, which stands in the gap between them. */
  .strip {
    position: absolute;
    z-index: 1;
    inset-block-start: 100%;
    inset-inline: var(--dock-inset, 30px);
    display: grid;
    grid-template-columns: minmax(0, 1fr) var(--dock-switch, 168px) minmax(0, 1fr);
    align-items: center;
    block-size: var(--dock-height, 40px);
    opacity: 0;
    pointer-events: none;
    transition: opacity var(--motion-fast) var(--ease-out);
  }

  .strip[data-open="true"] {
    opacity: 1;
    transition-delay: 80ms;
  }

  .side {
    display: flex;
    align-items: center;
    min-inline-size: 0;
    pointer-events: auto;
  }

  .start {
    grid-column: 1;
    justify-content: flex-start;
    padding-inline-start: 6px;
  }

  .end {
    grid-column: 3;
    justify-content: flex-end;
    padding-inline-end: 8px;
  }

  .start :global(.model-trigger) {
    min-inline-size: 0;
    max-inline-size: 100%;
    block-size: 28px;
    line-height: 28px;
  }

  .start :global(.trigger-level) {
    display: none;
  }

  .attach {
    display: grid;
    place-items: center;
    inline-size: 32px;
    block-size: 32px;
    padding: 0;
    border: 0;
    border-radius: var(--radius-control);
    background: transparent;
    color: var(--color-muted);
  }

  .attach:hover,
  .attach[aria-expanded="true"] {
    background: var(--row-hover);
    color: var(--color-text);
  }

  .attach[aria-disabled="true"] {
    opacity: 0.55;
  }

  .attach:focus-visible {
    outline: 2px solid var(--color-ring);
  }

  .chips {
    display: flex;
    align-items: center;
    min-inline-size: 0;
    padding-inline: 36px 12px;
  }

  .chips:not(:empty) {
    block-size: 28px;
  }

  .attach-panel {
    position: absolute;
    z-index: 3;
    inset-block-start: calc(100% + var(--dock-height, 0px) + 8px);
    inset-inline-start: 12px;
    inline-size: min(320px, calc(100% - 24px));
    max-block-size: var(--available);
    overflow: auto;
    padding: var(--menu-pad);
    border-radius: var(--radius-menu);
    background: var(--color-menu);
    box-shadow: var(--shadow-menu);
  }

  /* Why the agent did not take the words: one quiet line under the field,
     which keeps them. */
  .refusal {
    position: absolute;
    z-index: 1;
    inset-block-start: calc(100% + var(--dock-height, 0px) + 10px);
    inset-inline: 18px;
    margin: 0;
    padding: 7px 12px;
    border-radius: var(--radius-inset);
    background: var(--color-raised);
    box-shadow: var(--shadow-float);
    color: var(--color-label-secondary);
    font-size: var(--text-label);
    line-height: 17px;
  }

  .clear {
    display: flex;
    flex: none;
    align-items: center;
    block-size: 44px;
    margin-inline: 0 -8px;
  }

  .dock[data-docked="true"] .clear {
    block-size: 52px;
  }

  /* The results drop out of the notch into the page below it, read as the
     launcher's list: rows that name their kind at the edge and one
     highlight that glides between them. */
  .sheet {
    --row-radius: calc(var(--radius-panel) - 6px);
    --gap: 6px;

    position: absolute;
    inset-block-start: calc(100% + var(--dock-height, 0px) + var(--gap));
    inset-inline: 0;
    z-index: 1;
    max-block-size: var(--available);
    overflow: hidden;
    border-radius: var(--radius-panel);

    /* A sheet of frosted glass on the sky: the sky's own frost, laid where
       the picture lies beneath it, under the glass's tint. Stretching a
       small picture is the blur, so nothing is blurred as it opens. */
    background:
      linear-gradient(var(--sky-card), var(--sky-card)),
      var(--sky-frost, none) var(--sky-frost-x, 0) calc(var(--sky-frost-y, 0px) - var(--gap)) /
        var(--sky-frost-size, cover) no-repeat,
      var(--color-raised);
    box-shadow:
      inset 0 0 0 0.5px var(--sky-card-edge, var(--color-border)),
      inset 0 1px 0 var(--sky-card-rim, transparent),
      var(--shadow-float);
    transform-origin: 50% 0;
    animation: sheet-in 340ms var(--ease-emphasized) backwards;

    /* Its own layer while it shows: as it grows and settles, the sky under
       it is uncovered from what is already painted, never painted again. */
    will-change: transform;
  }

  /* From a field at the window's foot the sheet rises over the page above. */
  .dock[data-opens="up"] .sheet {
    inset-block: auto calc(100% + var(--gap));
    transform-origin: 50% 100%;
    animation-name: sheet-up;
  }

  /* The height goes straight for each answer as it lands, longer or
     shorter, in one long settle that picks up from wherever it is when the
     next answer comes mid-way. */
  .sheet[data-measured="true"] {
    transition: block-size var(--motion-slow) var(--ease-emphasized);
  }

  /* It unfolds out of the field: the edge travels down from the top while
     the sheet settles into place. The clip reaches past the sides and foot
     so its shadow is never cut, and only the opening is animated. */
  @keyframes sheet-in {
    from {
      opacity: 0;
      transform: translateY(-6px);
      clip-path: inset(0 -48px calc(100% - 12px) -48px);
    }

    to {
      clip-path: inset(0 -48px -48px -48px);
    }
  }

  @keyframes sheet-up {
    from {
      opacity: 0;
      transform: translateY(6px);
      clip-path: inset(calc(100% - 12px) -48px 0 -48px);
    }

    to {
      clip-path: inset(-48px -48px 0 -48px);
    }
  }

  .scroll {
    max-block-size: var(--available);
    overflow-y: auto;
    overscroll-behavior: contain;
  }

  /* Padding lives on the measured element so the animated height accounts for
     it. */
  .content {
    padding: 6px;
  }

  .empty {
    margin: 0;
    padding: 22px 12px;
    color: var(--color-faint);
    font-size: 13px;
    text-align: center;
  }

  .failure {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    padding: 8px 10px;
    color: var(--color-danger);
    font-size: 12px;
  }

  .failure button {
    padding: 5px 10px;
    border: 0;
    border-radius: var(--radius-inset);
    background: var(--color-fill);
    color: var(--color-text);
    cursor: default;
  }

  @media (prefers-reduced-motion: reduce) {
    .strip {
      transition: none;
    }

    .sheet,
    .dock[data-opens="up"] .sheet {
      animation: none;
    }

    .sheet[data-measured="true"] {
      transition: none;
    }
  }

  :global(:root[data-reduce-motion="true"]) :is(.sheet, .dock[data-opens="up"] .sheet) {
    animation: none;
  }

  :global(:root[data-reduce-motion="true"]) :is(.strip, .sheet[data-measured="true"]) {
    transition: none;
  }

  @media (forced-colors: active) {
    .sheet {
      border: 1px solid CanvasText;
    }
  }
</style>
