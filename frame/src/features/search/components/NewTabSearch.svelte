<script lang="ts">
  import { onMount, untrack, type Snippet } from "svelte";
  import { fade } from "svelte/transition";
  import { reducedMotion } from "$shared/lib/motion";
  import { isComposing } from "$shared/lib/keyboard";
  import { IS_MAC } from "$shared/platform";
  import { ArrowUp02Icon, Cancel01Icon, Search01Icon } from "@hugeicons/core-free-icons";
  import * as m from "$shared/i18n/messages";
  import IconButton from "$shared/ui/IconButton";
  import Button from "$shared/ui/Button";
  import Icon from "$shared/ui/Icon";
  import KeyHint from "$shared/ui/KeyHint";
  import ResultList from "./ResultList.svelte";
  import EngineMenu from "./EngineMenu.svelte";
  import AttachMenu from "./AttachMenu.svelte";
  import FieldChip from "./FieldChip.svelte";
  import type { AttachKind, FieldComposer } from "../lib/attach";
  import { createSearchSurface } from "../lib/search-surface.svelte";
  import { parkCaret } from "$shared/lib/parked-caret";
  import type { OperationDisposition } from "$shared/ipc/bindings";

  /** What the desk tells its field: the switch's side, whether an agent is
   *  offered, and where the keyboard goes down onto the desk. */
  type DeskAsk = {
    readonly agent: boolean;
    readonly offered: boolean;
    set: (mode: "search" | "agent") => void;
    open: (on: boolean) => void;
    /** ArrowDown with no list: true where the desk took the keyboard itself. */
    leave?: () => boolean;
  };

  let {
    tabId,
    loadMenu,
    onsettings,
    onactive,
    watchDesk,
    onleave,
    onready,
    desk = null,
    agentFocus = 0,
    dictation = 0,
    opens = "down",
    task,
    below,
  }: {
    onsettings?: () => void;
    tabId: string | null;
    loadMenu?: () => Promise<typeof import("$shared/ui/Menu")>;
    /** Whether a query is in the field, so the page can make room for it. */
    onactive?: (active: boolean) => void;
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
     * Agent and on ⌘Enter always. The picker chooses which agent that is.
     */
    desk?: { ask: DeskAsk; composer: FieldComposer | null; picker?: Snippet } | null;
    agentFocus?: number;
    dictation?: number;
    /** `task: …` saves the words as a task; resolves to the title saved, or null. */
    task?: {
      match: (text: string) => string | null;
      capture: (text: string) => Promise<string | null>;
    };
    /** A quiet line under the field while it is empty, such as a better desk for the last search. */
    below?: Snippet;
  } = $props();

  // The search session is bound to one blank tab for the life of this
  // component; Shell keys the surface on the active tab, so a change is a
  // remount, never a reassignment underneath a live session.
  const surface = createSearchSurface({
    tabId: untrack(() => tabId),
    destinations: [],
    onTool: () => {},
    watchDesk: () => watchDesk?.(),
    ...untrack(() =>
      task ? { taskCommand: task, onCapture: (text: string) => task.capture(text) } : {},
    ),
  });

  /** On a desk the field has its dock and grows with its lines, agent or not. */
  let docked = $derived(!!desk);
  /** An agent can take a request here. */
  let offered = $derived(!!desk?.ask.offered);
  let asking = $derived(offered && !!desk?.ask.agent);
  let composer = $derived(offered ? (desk?.composer ?? null) : null);
  let attach = $derived(composer && !composer.disabled ? (composer.attach ?? null) : null);
  /** The composer's own + and what already goes with the request, at the field's start. */
  let plus = $derived(docked && composer && !composer.disabled ? (composer.lead ?? null) : null);
  let chips = $derived(asking ? (attach?.chips ?? []) : []);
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
    const owner = composer;
    if (!owner) return;
    if (agentFocus !== focusedAgent) {
      focusedAgent = agentFocus;
      input?.focus();
      input?.setSelectionRange(input.value.length, input.value.length);
    }
    if (dictation !== dictated) {
      dictated = dictation;
      owner.dictate();
    }
  });
  /** What the agent needs first: said in place, and Enter starts nothing until it is there. */
  let needs = $derived(asking ? (composer?.needs ?? null) : null);
  async function send() {
    const to = composer;
    if (!to || sending || to.busy || !to.text.trim() || to.needs) return;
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
  /** Said under the field for a moment, in place of a toast. */
  let note = $state<string | null>(null);
  let noteTimer: ReturnType<typeof setTimeout> | undefined;
  const NOTE_MS = 4000;
  function say(text: string) {
    clearTimeout(noteTimer);
    note = text;
    noteTimer = setTimeout(() => (note = null), NOTE_MS);
  }
  $effect(() => () => clearTimeout(noteTimer));

  // A task saved from the field is said under it, and the field is clear again.
  $effect(() => {
    const title = surface.captured;
    if (title)
      untrack(() => {
        say(m.launcher_captured({ title }));
        surface.changed("");
      });
  });

  /** Attaching from Search turns the switch to Agent first, with its motion. */
  function attachKind(kind: AttachKind) {
    const to = attach;
    if (!to) return;
    if (!asking) {
      const words = surface.query;
      if (words.trim() && composer && !composer.text) {
        composer.change(words);
        surface.changed("");
      }
      desk?.ask.set("agent");
    }
    to.attach(kind);
    input?.focus();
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
  let strip = $derived(docked && engaged && !folded);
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
  /** The widest a character is drawn, so a line too short to wrap is known
   *  without asking the layout. */
  const WIDE_CHAR = 18;
  let lineWidth = 0;
  let grown = false;
  function fit() {
    const field = input;
    if (!field) return;
    const text = field.value;
    // Typing on one line never reads the layout: only words that could
    // reach a second line are measured.
    if (!docked || (!text.includes("\n") && text.length * WIDE_CHAR < lineWidth)) {
      if (grown) {
        field.style.blockSize = "";
        field.style.overflowY = "";
        grown = false;
      }
      return;
    }
    field.style.blockSize = "auto";
    const cap = LINES * LINE + PAD * 2;
    const height = field.scrollHeight;
    field.style.blockSize = `${Math.min(height, cap)}px`;
    field.style.overflowY = height > cap ? "auto" : "hidden";
    grown = true;
  }
  $effect(() => {
    void value;
    void docked;
    untrack(fit);
  });
  $effect(() => {
    const field = input;
    if (!field) return;
    const observer = new ResizeObserver(([entry]) => {
      lineWidth = entry!.contentBoxSize[0]!.inlineSize;
      fit();
    });
    observer.observe(field);
    return () => observer.disconnect();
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
      (surface.rows.length > 0 || surface.empty || surface.failed),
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
    if (focused && !asking) surface.applyCompletion(input);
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
  /** The list shows this many rows, then scrolls. */
  const MOST_ROWS = 9;
  const ROW = 40;
  function measure() {
    const box = root.getBoundingClientRect();
    const room = opens === "up" ? box.top - TOP_BAND : window.innerHeight - box.bottom - 32;
    available = Math.max(160, Math.min(MOST_ROWS * ROW + 12, room));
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
    if (!asking && (visible || surface.query) && surface.dismiss()) event.preventDefault();
    else if (strip) {
      event.preventDefault();
      folded = true;
    } else if (docked) {
      event.preventDefault();
      // Focus first releases a parked caret, so letting go leaves no caret behind.
      input?.focus();
      input?.blur();
    }
  }

  /** ArrowDown with no list: onto the desk's own things, else on to the page below. */
  function leave(event: KeyboardEvent) {
    if (desk?.ask.leave?.()) event.preventDefault();
    else if (onleave) {
      event.preventDefault();
      onleave();
    }
  }

  /** The caret stands at the very start, where Backspace takes the last chip. */
  const atStart = () => input?.selectionStart === 0 && input.selectionEnd === 0;

  /** Tab, or → at the end, keeps the completion standing in the field. */
  function accept(event: KeyboardEvent) {
    const field = input;
    if (!field || field.value === surface.query) return false;
    const end = field.value.length;
    if (field.selectionEnd !== end || field.selectionStart === end) return false;
    if (event.key === "Tab") event.preventDefault();
    field.setSelectionRange(end, end);
    surface.changed(field.value);
    return true;
  }

  function keydown(event: KeyboardEvent) {
    // See LauncherPanel: WebKit's committing keydown arrives after compositionend.
    if (surface.composing || isComposing(event)) return;
    if (event.key === "Escape") return escape(event);
    if (event.key === "Enter") {
      if (event.shiftKey && !event.altKey && !primary(event)) {
        // A new line where the field grows; a single-line field keeps one.
        if (!docked) event.preventDefault();
        return;
      }
      event.preventDefault();
      if (primary(event) && docked) {
        // ⌘Enter always means the agent; where there is none it says why.
        if (composer && !composer.disabled) toAgent();
        else say(m.field_agents_off());
      } else if (asking) {
        if (!event.altKey) void send();
      }
      // ⌥Enter (Alt+Enter) is the classic results page, never a map.
      else surface.submit(false, event.altKey);
      return;
    }
    if (event.key === "Backspace" && chips.length && atStart() && !event.shiftKey) {
      event.preventDefault();
      attach?.remove(chips.at(-1)!.id);
      return;
    }
    if ((event.key === "ArrowDown" || event.key === "ArrowUp") && inLines(event)) return;
    if (event.key === "Tab" && !event.shiftKey && offered && !value && !chips.length) {
      event.preventDefault();
      desk?.ask.set(asking ? "search" : "agent");
      return;
    }
    if (asking) {
      if (event.key === "ArrowDown") leave(event);
      return;
    }
    if (
      visible &&
      event.shiftKey &&
      (event.key === "Delete" || (IS_MAC && event.key === "Backspace" && surface.aimed)) &&
      surface.forget()
    ) {
      event.preventDefault();
    } else if (event.key === "Backspace" && surface.backspace()) {
      event.preventDefault();
    } else if ((event.key === "Tab" && !event.shiftKey) || event.key === "ArrowRight") {
      accept(event);
    } else if (event.key === "ArrowDown" && !visible) {
      leave(event);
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
    // A desk opens with its field in use, its engine or model in the dock, however it was
    // reached: from a row or New desk on the left side as much as from a key.
    const held = document.activeElement;
    const fromSide =
      docked &&
      held instanceof HTMLElement &&
      !!held.closest(".browser-sidebar") &&
      !held.isContentEditable &&
      !held.matches("input, textarea, select") &&
      !held.closest(FLOATING);
    if (held === document.body || fromSide) input?.focus();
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
  data-docked={docked}
  style:--available={`${available}px`}
  onfocusout={(event) => {
    if (event.relatedTarget instanceof Node && root.contains(event.relatedTarget)) return;
    surface.blurred();
  }}
>
  <div class="bar" role="search" data-glass-text>
    <label class="sr-only" for={uid}
      >{asking
        ? m.desk_agent_ask()
        : surface.activeShortcut
          ? m.search_shortcut_label({ name: surface.activeShortcut.name })
          : m.search_web()}</label
    >
    <!-- On a desk Search leads with its glass and Agent with the + for what goes with the
         request; the engine and the model wait in the dock below. -->
    <span class="lead" data-plus={(asking && (!!attach || !!plus)) || undefined}
      >{#if asking && attach}<AttachMenu
          offered={attach.offered}
          {loadMenu}
          onattach={attachKind}
        />{:else if asking && plus}<span class="plus">{@render plus()}</span
        >{:else if docked}{#if !asking}<span class="glass" aria-hidden="true"
            ><Icon icon={Search01Icon} size={17} /></span
          >{/if}{:else}<EngineMenu
          query={surface.query}
          awake={focused || parked || active}
          {loadMenu}
          {onsettings}
          onpick={picked}
        />{/if}</span
    >
    {#if chips.length}<span class="chips" role="list" aria-label={m.field_attached()}
        >{#each chips as chip (chip.id)}<span role="listitem"
            ><FieldChip {chip} onremove={() => attach?.remove(chip.id)} /></span
          >{/each}</span
      >{/if}
    <textarea
      id={uid}
      bind:this={input}
      rows="1"
      wrap={docked ? "soft" : "off"}
      {value}
      placeholder={asking
        ? composer?.continuing
          ? composer.placeholder
          : m.desk_field_agent_placeholder()
        : m.search_web_short()}
      role="combobox"
      aria-controls="newtab-search-results"
      aria-expanded={visible}
      aria-autocomplete={asking ? "none" : "both"}
      aria-activedescendant={visible && surface.selectedIndex >= 0
        ? `newtab-search-results-option-${surface.selectedIndex}`
        : undefined}
      aria-keyshortcuts={docked
        ? IS_MAC
          ? "Meta+Enter Alt+Enter Meta+/"
          : "Control+Enter Alt+Enter Control+/"
        : "Alt+Enter"}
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
    {#if docked}
      <!-- The end of the field says what Enter would do: switch while empty, send once there
           are words, and the voice for an empty ask. -->
      <span class="trail">
        {#if value.trim()}<IconButton
            icon={ArrowUp02Icon}
            label={asking ? m.work_env_send() : m.search_web()}
            variant="solid"
            shape="circle"
            size={15}
            buttonSize={30}
            disabled={asking && (!!needs || sending || !!composer?.busy)}
            onclick={() => {
              if (asking) void send();
              else surface.submit(false, false);
            }}
          />{:else if asking && composer && !composer.disabled && (composer.voice ?? composer.trail)}{@render (
            composer.voice ?? composer.trail
          )?.()}{:else if offered && !chips.length}<span class="switch-hint"
            ><KeyHint keys={["Tab"]} />{m.desk_field_switch_hint()}</span
          >{/if}
      </span>
    {:else if value}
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

  {#if docked}
    <div
      class="strip"
      role="group"
      aria-label={m.desk_field_strip()}
      data-open={strip}
      inert={!strip}
    >
      <!-- Search's engine or Agent's model. -->
      <div class="side start">
        {#if asking}{#if composer && !composer.disabled}{@render composer.model?.()}{/if}{:else}<EngineMenu
            query={surface.query}
            awake
            chip
            {loadMenu}
            {onsettings}
            onpick={picked}
          />{/if}
      </div>
    </div>
  {/if}
  {#if needs && !note}
    <p class="refusal needs" role="status">
      <span>{needs.text}</span><Button size="compact" variant="secondary" onclick={needs.act}
        >{needs.action}</Button
      >
    </p>
  {:else if note || (asking && refusal)}
    <p class="refusal" role="status">{note ?? refusal}</p>
  {:else if below && !visible && !active && !asking}
    <div class="below">{@render below()}</div>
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
          {#if surface.failed}
            <div class="failure" role="alert">
              {m.panel_action_failed()}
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
            variant="field"
            bind:ref={list}
            onhover={surface.hover}
            onrun={(row) => surface.activate(row)}
          />
          {#if surface.error === "too_long"}<p class="note">{m.field_too_long()}</p>{/if}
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

  /* The + is a round plate: it sits closer to the notch's curve than a bare glyph would. */
  .lead[data-plus] {
    margin-inline-start: -8px;
  }

  .plus {
    display: flex;
    align-items: center;
    min-inline-size: 0;
  }

  .glass {
    display: grid;
    place-items: center;
    color: var(--color-muted);
  }

  .trail {
    display: flex;
    flex: none;
    align-items: center;
    block-size: 52px;
    margin-inline-end: -8px;
  }

  .trail :global(.icon-button[data-variant="solid"]) {
    animation: send-in var(--motion-fast) var(--ease-out);
  }

  .switch-hint {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    padding-inline-end: 8px;
    color: var(--color-faint);
    font-size: var(--text-label);
    white-space: nowrap;
    animation: send-in var(--motion-fast) var(--ease-out);
  }

  @keyframes send-in {
    from {
      opacity: 0;
      transform: scale(0.92);
    }
  }

  .plus :global(.agent-tools) {
    gap: 4px;
  }

  /* Quiet at rest, a plate only under the pointer or while its panel is open. */
  .plus :global(.bar-tool.small:not(:hover, [data-state="open"])) {
    background: transparent;
    box-shadow: none;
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
    block-size: 52px;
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
    transition: opacity var(--motion-fast) var(--ease-out);
  }

  .strip[data-open="true"] {
    opacity: 1;
    transition-delay: 80ms;
  }

  .side {
    display: flex;
    align-items: center;
    gap: 2px;
    min-inline-size: 0;
    container-type: inline-size;
  }

  /* Too narrow to name the model whole: its mark alone, never a clipped letter. */
  @container (max-width: 132px) {
    .side :global(.model-trigger .trigger-name) {
      display: none;
    }
  }

  .start {
    grid-column: 1;
    justify-content: flex-start;
    padding-inline-start: 6px;
  }

  .side :global(.agent-tools) {
    min-inline-size: 0;
  }

  /* The model sits in the strip at its height, named alone and as quiet as the
     agent beside the switch: its effort is one press away in the picker. */
  .side :global(.model-trigger) {
    flex-shrink: 1;
    min-inline-size: 0;
    max-inline-size: 100%;
    block-size: 28px;
    line-height: 28px;
  }

  .side :global(.model-trigger:not(:hover, [data-state="open"])) {
    background: transparent;
    box-shadow: none;
  }

  .side :global(.trigger-level) {
    display: none;
  }

  .side > :global(*) {
    min-inline-size: 0;
  }

  /* Why the agent did not take the words: one quiet line under the field,
     which keeps them. */
  .below {
    position: absolute;
    z-index: 1;
    inset-block-start: calc(100% + var(--dock-height, 0px) + 10px);
    inset-inline: 18px;
    display: flex;
    justify-content: center;
  }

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

  .refusal.needs {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    padding-block: 5px;
    padding-inline-end: 6px;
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

    /* One solid raised sheet, lifted by its shadow alone: nothing beneath
       reads through it and no line is drawn round it. */
    background: var(--color-raised);
    box-shadow: var(--shadow-panel);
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

  /* Attachments stand before the words, centred on the first line. */
  .chips {
    display: flex;
    flex: none;
    flex-wrap: wrap;
    gap: 4px;
    max-inline-size: 55%;
    margin-block: 14px;
  }

  .note {
    margin: 0;
    padding: 2px 12px 6px;
    color: var(--color-muted);
    font-size: var(--text-label);
    line-height: 16px;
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

    .trail :global(.icon-button[data-variant="solid"]),
    .switch-hint {
      animation-name: fade-in;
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

  :global(:root[data-reduce-motion="true"])
    :is(.trail :global(.icon-button[data-variant="solid"]), .switch-hint) {
    animation-name: fade-in;
  }

  @keyframes fade-in {
    from {
      opacity: 0;
    }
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
