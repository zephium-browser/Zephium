<script lang="ts">
  import { tick, untrack, type Snippet } from "svelte";
  import * as tools from "$session/tools.svelte";
  import { COMPACT_WIDTH, PANEL_GAP, fullColumnShown } from "$session/sidebar-mode.svelte";
  import { IS_MAC } from "$shared/platform";
  import { OUTSIDE_POINTER_DOWN, raiseChrome } from "$session/chrome-raise";
  import { duration, easing, reducedMotion } from "$shared/lib/motion";
  import * as m from "$shared/i18n/messages";

  let {
    anchor,
    away = false,
    columnWidth,
    overPage = false,
    children,
  }: {
    /** The column the panel stands beside. */
    anchor: HTMLElement | undefined;
    /** The column is the hidden card. */
    away?: boolean;
    /** Read so the panel follows the column as it is resized. */
    columnWidth: number;
    /** A native page is in front, so the chrome must be raised over it. */
    overPage?: boolean;
    children: Snippet<[tools.ToolKind]>;
  } = $props();

  /** The window's own gutter round the panel. */
  const GUTTER = 8;
  /** Beside the icon column the panel starts under the window's lights row,
   *  so it never crowds the lights. */
  const LIGHTS_ROW = 44;
  /** The main view always keeps this much of itself in sight beside a panel. */
  const KEEP_VISIBLE = 160;
  const MIN_WIDTH = 280;

  let kind = $derived(tools.activeTool());
  let expanded = $derived(tools.isExpanded());
  /** The tool drawn: it outlives the open one while the panel leaves. */
  let shown = $state<tools.ToolKind | null>(null);
  let leaving = $state(false);
  let box = $state<HTMLElement>();
  let start = $state(0);
  let viewport = $state({ width: window.innerWidth, height: window.innerHeight });
  let rtl = $state(false);

  /** How far from the window's inline-start edge the panel begins. */
  function measure() {
    if (!anchor) return;
    rtl = getComputedStyle(anchor).direction === "rtl";
    // Offsets ignore the card's slide, so the panel stands where the column
    // comes to rest rather than where it is on the way.
    const left = (anchor.offsetParent?.getBoundingClientRect().left ?? 0) + anchor.offsetLeft;
    start = Math.round((rtl ? window.innerWidth - left : left + anchor.offsetWidth) + PANEL_GAP);
  }

  $effect(() => {
    void columnWidth;
    void away;
    void kind;
    if (!anchor) return;
    measure();
    const observer = new ResizeObserver(measure);
    observer.observe(anchor, { box: "border-box" });
    const resized = () => {
      viewport = { width: window.innerWidth, height: window.innerHeight };
      measure();
    };
    window.addEventListener("resize", resized);
    return () => {
      observer.disconnect();
      window.removeEventListener("resize", resized);
    };
  });

  const room = $derived(Math.max(0, viewport.width - start - GUTTER));
  const top = $derived(IS_MAC && columnWidth <= COMPACT_WIDTH ? LIGHTS_ROW : GUTTER);
  const width = $derived.by(() => {
    if (shown === null) return 0;
    if (expanded && tools.expandable(shown)) return room;
    return Math.max(
      Math.min(tools.panelWidth(shown), room - KEEP_VISIBLE),
      Math.min(MIN_WIDTH, room),
    );
  });
  const sheet = $derived(shown !== null && expanded && tools.expandable(shown));
  /** A chooser has the full column out: the panel waits, kept, behind it. */
  const covered = $derived(fullColumnShown());

  // Opening, swapping and leaving. A swap keeps the panel and trades its
  // contents; leaving plays out before the panel is taken away.
  let left: ReturnType<typeof setTimeout> | undefined;
  $effect(() => {
    const next = kind;
    untrack(() => {
      clearTimeout(left);
      if (next !== null) {
        leaving = false;
        shown = next;
        return;
      }
      if (shown === null) return;
      if (reducedMotion()) {
        finish();
        return;
      }
      leaving = true;
      left = setTimeout(finish, duration("fast"));
    });
  });
  $effect(() => () => clearTimeout(left));

  function finish() {
    leaving = false;
    shown = null;
    lower();
    void giveBackFocus();
  }

  async function giveBackFocus() {
    const opener = tools.takeOpener();
    await tick();
    if (
      opener?.isConnected &&
      !opener.closest("[hidden], [inert]") &&
      !opener.matches(":disabled") &&
      opener.getClientRects().length > 0 &&
      (document.activeElement === document.body || document.activeElement === null)
    )
      opener.focus({ preventScroll: true });
  }

  // The main view learns how much of it the panel covers; a sheet covers it all.
  $effect(() => {
    const open = shown !== null && !leaving && !covered && !sheet;
    tools.setCover(open ? width + PANEL_GAP : 0);
  });
  $effect(() => () => tools.setCover(0));

  // Width changes travel: a swap between tools of another width quickly, the
  // sheet growing from the panel and folding back slowly. The contents are
  // laid out once at the final width, so only the edge moves.
  let drawnWidth = 0;
  $effect(() => {
    const next = width;
    const growing = sheet;
    untrack(() => {
      const from = drawnWidth;
      drawnWidth = next;
      if (!box || from === 0 || from === next || reducedMotion()) return;
      box.animate([{ width: `${from}px` }, { width: `${next}px` }], {
        duration: duration(growing || from > next + 100 ? "slow" : "fast"),
        easing: easing("emphasized"),
      });
    });
  });

  // The chrome comes over the page once the panel's first frame is drawn, so
  // nothing past the panel is ever uncovered, and goes back beneath once the
  // panel has left. The sheet takes the main view.
  let raised: "tool_panel" | "sheet" | null = null;
  function lower() {
    if (raised === null) return;
    const purpose = raised;
    raised = null;
    void raiseChrome(null, purpose);
  }
  $effect(() => {
    const open = shown !== null && !leaving && !covered;
    const purpose = sheet ? "sheet" : "tool_panel";
    const x = rtl ? viewport.width - start - width : start;
    const rect = box && open ? new DOMRect(x, top, width, viewport.height - top - GUTTER) : null;
    const wanted = overPage && open && rect !== null;
    return untrack(() => {
      if (!wanted) {
        // A leaving panel lowers the chrome once it has gone.
        if (shown !== null && leaving) return;
        lower();
        return;
      }
      let frame = requestAnimationFrame(() => {
        frame = requestAnimationFrame(() => {
          frame = 0;
          if (raised !== null && raised !== purpose) void raiseChrome(null, raised);
          raised = purpose;
          void raiseChrome(rect, purpose);
        });
      });
      return () => cancelAnimationFrame(frame);
    });
  });
  $effect(() => () => lower());

  // Focus moves into the panel: to what the tool marks as its first control
  // once its view has loaded, or else to the panel itself.
  $effect(() => {
    const current = shown;
    if (current === null || !box) return;
    const panel = box;
    return untrack(() => {
      const target = () =>
        panel.querySelector<HTMLElement>("[data-tool-focus]:not(:disabled)") ??
        panel.querySelector<HTMLElement>('.shared-tool-search input, input[type="search"]');
      const settle = () => {
        const into = target();
        if (!into) return false;
        if (!panel.contains(document.activeElement) || document.activeElement === panel)
          into.focus({ preventScroll: true });
        return true;
      };
      if (!panel.contains(document.activeElement)) panel.focus({ preventScroll: true });
      if (settle()) return;
      const watch = new MutationObserver(() => {
        if (settle()) watch.disconnect();
      });
      watch.observe(panel, { childList: true, subtree: true });
      const giveUp = setTimeout(() => watch.disconnect(), 1500);
      return () => {
        watch.disconnect();
        clearTimeout(giveUp);
      };
    });
  });

  // Escape leaves whatever inside the panel takes it first: an open menu, then
  // a field typed in, then the sheet, then the panel.
  function escape(event: KeyboardEvent) {
    if (
      event.key !== "Escape" ||
      event.defaultPrevented ||
      event.isComposing ||
      kind === null ||
      fullColumnShown() ||
      !box
    )
      return;
    if (box.querySelector('[data-open="true"]')) return;
    const active = document.activeElement;
    const typing =
      active instanceof HTMLElement &&
      (active.isContentEditable ||
        active instanceof HTMLInputElement ||
        active instanceof HTMLTextAreaElement);
    if (typing && !box.contains(active)) return;
    event.preventDefault();
    if (typing) {
      active.blur();
      box.focus({ preventScroll: true });
      return;
    }
    if (expanded) tools.fold();
    else tools.close();
  }

  // An empty field inside the panel holds nothing to leave, so Escape there
  // goes straight to the panel, ahead of the field's own handler.
  function escapeEmptyField(event: KeyboardEvent) {
    if (
      event.key !== "Escape" ||
      event.defaultPrevented ||
      event.isComposing ||
      kind === null ||
      fullColumnShown() ||
      !box
    )
      return;
    const active = document.activeElement;
    if (!(active instanceof HTMLElement) || !box.contains(active)) return;
    if (box.querySelector('[data-open="true"]')) return;
    const empty =
      active instanceof HTMLTextAreaElement ||
      (active instanceof HTMLInputElement && TEXT_INPUTS.has(active.type))
        ? active.value === ""
        : active.isContentEditable && (active.textContent ?? "").trim() === "";
    if (!empty) return;
    event.preventDefault();
    event.stopPropagation();
    if (expanded) {
      box.focus({ preventScroll: true });
      tools.fold();
      return;
    }
    active.blur();
    tools.close();
  }
  const TEXT_INPUTS = new Set(["text", "search", "url", "email", "tel", "password", "number"]);

  function keys(event: KeyboardEvent) {
    if (event.key !== "Enter" || !(event.metaKey || event.ctrlKey) || shown === null) return;
    if (!tools.expandable(shown)) return;
    event.preventDefault();
    if (expanded) tools.fold();
    else tools.expand();
  }

  // The first press beside the panel only closes it: it never reaches the
  // page or the desk under it. Windows reports it from its input shield.
  function outside(event: PointerEvent) {
    event.preventDefault();
    event.stopPropagation();
    tools.close();
  }
  $effect(() => {
    if (shown === null) return;
    const shielded = (event: Event) => {
      if (!(event instanceof CustomEvent)) return;
      if (event.detail === "tool_panel" || event.detail === "sheet") tools.close();
    };
    window.addEventListener(OUTSIDE_POINTER_DOWN, shielded);
    return () => window.removeEventListener(OUTSIDE_POINTER_DOWN, shielded);
  });
</script>

<svelte:window onkeydown={escape} onkeydowncapture={escapeEmptyField} />

{#if shown !== null}
  <div
    class="tool-panel-catcher"
    hidden={covered}
    style:inset-inline-start={`${Math.max(0, start - PANEL_GAP)}px`}
    role="presentation"
    aria-hidden="true"
    data-leaving={leaving || undefined}
    onpointerdown={outside}
  ></div>
  <div
    bind:this={box}
    class="tool-panel"
    role="dialog"
    aria-modal="false"
    aria-label={m.tool_panel_label()}
    tabindex="-1"
    data-tool={shown}
    data-sheet={sheet || undefined}
    data-leaving={leaving || undefined}
    style:inset-inline-start={`${start}px`}
    style:inset-block-start={`${top}px`}
    style:width={`${width}px`}
    style:--tool-panel-width={`${width}px`}
    hidden={covered}
    inert={leaving || covered}
    onkeydown={keys}
  >
    {#key shown}<div class="tool-panel-body">{@render children(shown)}</div>{/key}
  </div>
{/if}

<style>
  /* Takes the first press beside the panel, over the desk or a raised page. */
  .tool-panel-catcher {
    position: fixed;
    inset-block: 0;
    inset-inline-end: 0;
    z-index: 24;
  }

  .tool-panel-catcher[data-leaving] {
    pointer-events: none;
  }

  /* A sheet of the window's own material beside the column. It floats over
     the main view and never moves or resizes it. Opaque, so a page under the
     raised chrome costs nothing to show around it. */
  .tool-panel {
    position: fixed;
    inset-block: 8px;
    z-index: 25;
    display: flex;
    overflow: hidden;
    border-radius: var(--radius-panel);
    background: var(--sidebar-card);
    box-shadow: var(--shadow-panel);
    color: var(--color-text);
    outline: none;
    contain: layout paint;
    animation: tool-panel-in var(--motion-base) var(--ease-emphasized) both;
  }

  .tool-panel[hidden] {
    display: none;
  }

  .tool-panel:dir(rtl) {
    animation-name: tool-panel-in-rtl;
  }

  .tool-panel[data-leaving] {
    animation: tool-panel-out var(--motion-fast) var(--ease-exit) both;
  }

  /* Laid out at the final width, so a growing edge never reflows it. */
  .tool-panel-body {
    display: flex;
    flex: none;
    flex-direction: column;
    inline-size: var(--tool-panel-width);
    min-block-size: 0;
    animation: tool-panel-swap var(--motion-fast) var(--ease-out) both;
  }

  .tool-panel-body > :global(*) {
    flex: 1;
    min-block-size: 0;
  }

  @keyframes tool-panel-in {
    from {
      opacity: 0;
      translate: -12px 0;
    }
  }

  @keyframes tool-panel-in-rtl {
    from {
      opacity: 0;
      translate: 12px 0;
    }
  }

  @keyframes tool-panel-out {
    to {
      opacity: 0;
      translate: -8px 0;
    }
  }

  @keyframes tool-panel-swap {
    from {
      opacity: 0;
    }
  }

  @media (forced-colors: active) {
    .tool-panel {
      border: 1px solid CanvasText;
    }
  }

  @media (prefers-reduced-motion: reduce) {
    .tool-panel {
      animation-name: tool-panel-fade;
      animation-duration: var(--motion-fast);
    }
  }

  :global(:root[data-reduce-motion="true"]) .tool-panel {
    animation-name: tool-panel-fade;
    animation-duration: var(--motion-fast);
  }

  @keyframes tool-panel-fade {
    from {
      opacity: 0;
    }
  }
</style>
