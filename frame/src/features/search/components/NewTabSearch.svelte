<script lang="ts">
  import { onMount, untrack } from "svelte";
  import { fade } from "svelte/transition";
  import { reducedMotion } from "$shared/lib/motion";
  import { Cancel01Icon } from "@hugeicons/core-free-icons";
  import * as m from "$shared/i18n/messages";
  import SearchField from "$shared/ui/SearchField";
  import IconButton from "$shared/ui/IconButton";
  import type { DeskComposer } from "$domain/work-environment";
  import ResultList from "./ResultList.svelte";
  import EngineMenu from "./EngineMenu.svelte";
  import { createSearchSurface } from "../lib/search-surface.svelte";
  import { parkCaret } from "$shared/lib/parked-caret";
  import type { OperationDisposition } from "$shared/ipc/bindings";
  import type { HomeField } from "$domain/home";

  let {
    tabId,
    loadMenu,
    onsettings,
    onactive,
    home,
    watchDesk,
    onleave,
    onready,
    agent = null,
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
     * Set while the desk's field asks the agent: what is typed goes to it on
     * Enter, never to a search's suggestions.
     */
    agent?: { composer: DeskComposer | null; back: () => void } | null;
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

  let asking = $derived(!!agent);
  let said = $derived(agent?.composer?.text ?? "");
  let refusal = $state<string | null>(null);
  let sending = $state(false);
  let was = false;
  $effect.pre(() => {
    const now = asking;
    const composer = agent?.composer;
    if (now && !composer) return;
    untrack(() => {
      if (now === was) return;
      was = now;
      refusal = null;
      if (now && surface.query) {
        if (composer && !composer.text) composer.change(surface.query);
        surface.changed("");
      }
    });
  });
  let focusedAgent = untrack(() => agentFocus);
  let dictated = untrack(() => dictation);
  $effect(() => {
    const owner = agent?.composer;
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
  const loadMark = () => import("$shared/ui/AgentMark");
  async function send() {
    const to = agent?.composer;
    if (!to || sending || to.busy || !to.text.trim()) return;
    sending = true;
    refusal = null;
    try {
      const result = await to.submit();
      if (agent?.composer === to) refusal = result;
    } catch {
      if (agent?.composer === to) refusal = m.work_request_failed();
    } finally {
      sending = false;
    }
  }
  function agentKey(event: KeyboardEvent) {
    if (event.key === "ArrowDown" && onleave) {
      event.preventDefault();
      onleave();
    } else if (event.key === "Escape") {
      event.preventDefault();
      agent?.back();
    } else if (event.key === "Enter" && !event.isComposing) {
      event.preventDefault();
      void send();
    }
  }

  let input = $state<HTMLInputElement>();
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
    surface.open &&
      active &&
      (surface.rows.length > 0 || surface.empty || surface.failed || surface.error !== "none"),
  );

  $effect(() => {
    surface.setList(list);
  });
  $effect(() => {
    const report = onactive;
    const value = active;
    untrack(() => report?.(value));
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

  function keydown(event: KeyboardEvent) {
    // See LauncherPanel: WebKit's committing keydown arrives after compositionend.
    if (surface.composing || event.isComposing || event.keyCode === 229) return;
    if (asking) return agentKey(event);
    if (event.key === "Backspace" && surface.backspace()) {
      event.preventDefault();
    } else if (event.key === "ArrowDown" && !visible && onleave) {
      event.preventDefault();
      onleave();
    } else if (event.key === "ArrowDown" || event.key === "ArrowUp") {
      event.preventDefault();
      void surface.move(event.key === "ArrowDown" ? 1 : -1);
    } else if (event.key === "Escape") {
      if (surface.dismiss()) event.preventDefault();
    } else if (event.key === "Enter") {
      event.preventDefault();
      // ⌘Enter (Ctrl+Enter) is a plain search: its results page, never a map.
      surface.submit(false, homed && (event.metaKey || event.ctrlKey));
    }
  }

  onMount(() => {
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
    window.addEventListener("resize", measure);
    const stop = surface.mount();
    const unpark = input ? parkCaret(input, (value) => (parked = value)) : () => {};
    return () => {
      window.removeEventListener("resize", measure);
      unpark();
      stop();
    };
  });
</script>

<div
  bind:this={root}
  class="dock"
  data-shortcut={surface.activeShortcut?.id}
  data-active={active}
  data-open={visible}
  data-opens={opens}
  style:--available={`${available}px`}
  onfocusout={(event) => {
    if (event.relatedTarget instanceof Node && root.contains(event.relatedTarget)) return;
    surface.blurred();
  }}
>
  <div class="bar" data-glass-text>
    <div class="bar-field">
      <SearchField
        size="page"
        label={asking
          ? m.desk_agent_ask()
          : surface.activeShortcut
            ? m.search_shortcut_label({ name: surface.activeShortcut.name })
            : m.search_web()}
        placeholder={asking
          ? (agent?.composer?.placeholder ?? m.desk_agent_placeholder())
          : m.search_web_short()}
        value={asking ? said : surface.query}
        bind:ref={input}
        oninput={asking
          ? (next) => {
              agent?.composer?.change(next);
              refusal = null;
            }
          : surface.changed}
        onsubmit={() => (asking ? void send() : surface.submit())}
        inputProps={{
          role: "combobox",
          "aria-controls": "newtab-search-results",
          "aria-expanded": visible,
          "aria-autocomplete": "both",
          "aria-activedescendant":
            visible && surface.selectedIndex >= 0
              ? `newtab-search-results-option-${surface.selectedIndex}`
              : undefined,
          maxlength: asking ? 8192 : 2048,
          readonly: asking && !agent?.composer,
          spellcheck: false,
          autocapitalize: "off",
          autocorrect: "off",
          // Room for the clear control, which is placed over the field rather
          // than threaded through the shared primitive for one caller's sake.
          style: (asking ? said : surface.query) ? "padding-inline-end: 40px" : undefined,
          onkeydown: keydown,
          onfocus: () => {
            focused = true;
            measure();
            if (!asking) surface.focused();
          },
          onblur: () => (focused = false),
          oncompositionstart: () => {
            if (!asking) surface.compositionStart();
          },
          oncompositionend: (event) => {
            const text = event.currentTarget.value;
            if (asking) {
              agent?.composer?.change(text);
              refusal = null;
            } else surface.compositionEnd(text);
          },
        }}
      >
        {#snippet lead()}{#if asking}<span class="agent-lead"
              >{#await loadMark() then { default: AgentMark }}<AgentMark size={16} />{/await}</span
            >{:else}<EngineMenu
              query={surface.query}
              awake={focused || parked || active}
              {loadMenu}
              {onsettings}
              onpick={picked}
            />{/if}{/snippet}
      </SearchField>
      {#if asking ? said : surface.query}
        <span class="clear">
          <IconButton
            icon={Cancel01Icon}
            label={m.panel_clear_search()}
            onclick={() => {
              if (asking) agent?.composer?.change("");
              else surface.changed("");
              input?.focus();
            }}
          />
        </span>
      {/if}
    </div>
    {#if asking && agent?.composer && !agent.composer.disabled}<div class="agent-accessories">
        {@render agent.composer.tools?.()}
      </div>{/if}
  </div>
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
  .agent-accessories {
    display: flex;
    flex: none;
    align-items: center;
  }

  /* The field fills the notch, centred in it with a little glass all round. */
  .dock {
    position: relative;
    display: flex;
    align-items: center;
    block-size: 100%;
    padding-block: 3px;
    text-align: start;
  }

  .bar {
    display: flex;
    align-items: center;
    inline-size: 100%;
  }

  .bar-field {
    position: relative;
    flex: 1;
    min-inline-size: 0;
  }

  /* The notch is the field's shape and material, so the field inside it is
     only its words. Set here rather than as a size of the shared field, which
     every page would pay for on behalf of this one. */
  .dock .bar :global(.ui-search[data-size]),
  .dock .bar :global(.ui-search[data-size]:hover),
  .dock .bar :global(.ui-search[data-size]:focus-within) {
    min-height: 44px;
    padding-inline: 18px;
    gap: 11px;
    border-radius: 0;
    background: transparent;
    box-shadow: none;
  }

  .dock .bar :global(.ui-search[data-size] > svg) {
    inline-size: 16px;
    block-size: 16px;
  }

  .dock .bar :global(.ui-search[data-size] input) {
    height: 44px;
    font-size: 15px;
    letter-spacing: -0.008em;
  }

  .agent-lead {
    display: grid;
    flex: none;
    place-items: center;
    inline-size: 24px;
    block-size: 24px;
  }

  /* Why the agent did not take the words: one quiet line under the field,
     which keeps them. */
  .refusal {
    position: absolute;
    z-index: 1;
    inset-block-start: calc(100% + 10px);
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
    position: absolute;
    inset-block: 0;
    inset-inline-end: 10px;
    display: flex;
    align-items: center;
  }

  /* The results drop out of the notch into the page below it, read as the
     launcher's list: rows that name their kind at the edge and one
     highlight that glides between them. */
  .sheet {
    --row-radius: calc(var(--radius-panel) - 6px);
    --gap: 6px;

    position: absolute;
    inset-block-start: calc(100% + var(--gap));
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

  :global(:root[data-reduce-motion="true"]) .sheet[data-measured="true"] {
    transition: none;
  }

  @media (forced-colors: active) {
    .sheet {
      border: 1px solid CanvasText;
    }
  }
</style>
