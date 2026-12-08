<script lang="ts">
  import { tick, untrack, type Snippet } from "svelte";
  import { isComposing } from "$shared/lib/keyboard";
  import * as tools from "$session/tools.svelte";
  import { fullColumnShown } from "$session/sidebar-mode.svelte";
  import { OUTSIDE_POINTER_DOWN, raiseChrome } from "$session/chrome-raise";
  import * as m from "$shared/i18n/messages";

  let {
    overPage = false,
    children,
  }: {
    /** A native page is in front, so a sheet raises the chrome over it. */
    overPage?: boolean;
    children: Snippet<[tools.ToolKind]>;
  } = $props();

  /** The window's own gutter round the sheet. */
  const GUTTER = 8;

  let kind = $derived(tools.activeTool());
  let expanded = $derived(tools.isExpanded());
  let box = $state<HTMLElement>();
  let slot = $state<HTMLElement>();
  const sheet = $derived(kind !== null && expanded && tools.expandable(kind));
  /** A chooser has the full column out: the tool waits, kept, behind it. */
  const covered = $derived(fullColumnShown());

  // The tool stands in the sidebar's place; closing gives focus back to what opened it.
  let shownKind: tools.ToolKind | null = null;
  $effect(() => {
    const next = kind;
    untrack(() => {
      if (shownKind !== null && next === null) void giveBackFocus();
      shownKind = next;
    });
  });

  async function giveBackFocus() {
    const opener = tools.takeOpener();
    await tick();
    const tool = opener?.dataset.tool;
    // The toolbar is drawn again as the sidebar unfolds: its button by the same name.
    const target =
      opener?.isConnected || !tool
        ? opener
        : document.querySelector<HTMLElement>(`.toolbar [data-tool="${CSS.escape(tool)}"]`);
    if (
      target?.isConnected &&
      !target.closest("[hidden], [inert]") &&
      !target.matches(":disabled") &&
      target.getClientRects().length > 0 &&
      (document.activeElement === document.body || document.activeElement === null)
    )
      target.focus({ preventScroll: true });
  }

  // Grown into a sheet, the tool covers the main view from its own edge to the
  // window's, and the chrome comes over the page for it.
  let sheetStart = $state(0);
  // Below the lights' row, so the sheet's header never sits under the lights or the sidebar's own row.
  let sheetTop = $state(GUTTER);
  let viewport = $state({ width: window.innerWidth, height: window.innerHeight });
  $effect(() => {
    if (!sheet || !slot) return;
    const measure = () => {
      viewport = { width: window.innerWidth, height: window.innerHeight };
      sheetStart = Math.round(slot?.getBoundingClientRect().left ?? 0);
      sheetTop = Math.max(GUTTER, Math.round(slot?.getBoundingClientRect().top ?? 0));
    };
    measure();
    window.addEventListener("resize", measure);
    return () => window.removeEventListener("resize", measure);
  });
  let raised = false;
  function lower() {
    if (!raised) return;
    raised = false;
    void raiseChrome(null, "sheet");
  }
  $effect(() => {
    const wanted = sheet && overPage && !covered;
    const rect = new DOMRect(
      sheetStart,
      sheetTop,
      Math.max(1, viewport.width - sheetStart - GUTTER),
      Math.max(1, viewport.height - sheetTop - GUTTER),
    );
    return untrack(() => {
      if (!wanted) {
        lower();
        return;
      }
      let frame = requestAnimationFrame(() => {
        frame = requestAnimationFrame(() => {
          frame = 0;
          raised = true;
          void raiseChrome(rect, "sheet");
        });
      });
      return () => cancelAnimationFrame(frame);
    });
  });
  $effect(() => () => lower());
  // Windows' input shield takes a press beside the raised sheet: it folds back.
  $effect(() => {
    if (!sheet) return;
    const shielded = (event: Event) => {
      if (event instanceof CustomEvent && event.detail === "sheet") tools.fold();
    };
    window.addEventListener(OUTSIDE_POINTER_DOWN, shielded);
    return () => window.removeEventListener(OUTSIDE_POINTER_DOWN, shielded);
  });

  // Focus moves into the tool: to what it marks as its first control once its
  // view has loaded, or else to the tool itself.
  $effect(() => {
    const current = kind;
    if (current === null || !box) return;
    const panel = box;
    return untrack(() => {
      const target = () =>
        panel.querySelector<HTMLElement>("[data-tool-focus]:not(:disabled)") ??
        panel.querySelector<HTMLElement>('input[type="search"]');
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

  // Escape leaves whatever inside the tool takes it first: an open menu, then
  // a field typed in, then the sheet, then the tool.
  function escape(event: KeyboardEvent) {
    if (
      event.key !== "Escape" ||
      event.defaultPrevented ||
      isComposing(event) ||
      kind === null ||
      covered ||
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
    // What has focus beside the tool, outside the left side, keeps its Escape.
    const elsewhere =
      active instanceof HTMLElement &&
      active !== document.body &&
      !box.contains(active) &&
      !active.closest(".browser-sidebar");
    if (!typing && elsewhere) return;
    event.preventDefault();
    if (typing) {
      active.blur();
      box.focus({ preventScroll: true });
      return;
    }
    if (expanded) tools.fold();
    else tools.close();
  }

  // An empty field inside the tool holds nothing to leave, so Escape there
  // goes straight to the tool, ahead of the field's own handler.
  function escapeEmptyField(event: KeyboardEvent) {
    if (
      event.key !== "Escape" ||
      event.defaultPrevented ||
      isComposing(event) ||
      kind === null ||
      covered ||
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

  // ⌘↩ inside the tool grows it into a sheet and folds it back.
  function keys(event: KeyboardEvent) {
    if (event.key !== "Enter" || !(event.metaKey || event.ctrlKey) || kind === null) return;
    if (event.defaultPrevented || !box?.contains(document.activeElement)) return;
    if (!tools.expandable(kind)) return;
    event.preventDefault();
    if (expanded) tools.fold();
    else tools.expand();
  }
</script>

<svelte:window
  onkeydown={(event) => {
    escape(event);
    keys(event);
  }}
  onkeydowncapture={escapeEmptyField}
/>

{#if kind !== null}
  <div bind:this={slot} class="tool-slot" hidden={covered}>
    <div
      bind:this={box}
      class="tool-panel"
      role="region"
      aria-label={m.tool_panel_label()}
      tabindex="-1"
      data-tool={kind}
      data-sheet={sheet || undefined}
      style:inset-inline-start={sheet ? `${sheetStart}px` : undefined}
      style:inset-block-start={sheet ? `${sheetTop}px` : undefined}
      inert={covered}
    >
      {#key kind}<div class="tool-panel-body">{@render children(kind)}</div>{/key}
    </div>
  </div>
{/if}

<style>
  /* The tool in the sidebar's place: the column's own material, no card of
     its own, so the left side stays one sheet as it changes. */
  .tool-slot {
    position: relative;
    display: flex;
    flex: 1;
    min-inline-size: 0;
    min-block-size: 0;
    padding-block-end: var(--sidebar-inset);
  }

  .tool-slot[hidden] {
    display: none;
  }

  .tool-panel {
    display: flex;
    flex: 1;
    min-inline-size: 0;
    overflow: hidden;
    border-radius: var(--radius-panel);
    color: var(--color-text);
    outline: none;
    contain: layout paint;
  }

  /* Grown, the tool covers the main view as a sheet of its own. */
  .tool-panel[data-sheet] {
    position: fixed;
    inset-block: 8px;
    inset-inline-end: 8px;
    z-index: 25;
    background: var(--sidebar-card);
    box-shadow: var(--shadow-panel);
    animation: tool-sheet-in var(--motion-base) var(--ease-emphasized) both;
  }

  .tool-panel-body {
    display: flex;
    flex: 1;
    flex-direction: column;
    min-inline-size: 0;
    min-block-size: 0;
    animation: tool-panel-swap var(--motion-base) var(--ease-out) both;
  }

  .tool-panel-body > :global(*) {
    flex: 1;
    min-block-size: 0;
  }

  @keyframes tool-panel-swap {
    from {
      opacity: 0;
      translate: 0 4px;
    }
  }

  @keyframes tool-sheet-in {
    from {
      opacity: 0;
    }
  }

  @media (forced-colors: active) {
    .tool-panel[data-sheet] {
      border: 1px solid CanvasText;
    }
  }

  @media (prefers-reduced-motion: reduce) {
    .tool-panel-body,
    .tool-panel[data-sheet] {
      animation-name: tool-sheet-in;
      animation-duration: var(--motion-fast);
    }
  }

  :global(:root[data-reduce-motion="true"]) :is(.tool-panel-body, .tool-panel[data-sheet]) {
    animation-name: tool-sheet-in;
    animation-duration: var(--motion-fast);
  }
</style>
