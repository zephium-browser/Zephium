<script lang="ts">
  import {
    applyDragWidth,
    isHidden,
    claimSidebarResizeOwner,
    sidebarResizeRevision,
    beginSidebarResize,
    finishSidebarResize,
    cancelSidebarResize,
    previewDragWidth,
    sidebarResizeActive,
    resolveDragWidth,
    COMPACT_WIDTH,
    MAX_EXPANDED_WIDTH,
    MIN_EXPANDED_WIDTH,
  } from "$session/sidebar-mode.svelte";
  import { commands } from "$shared/ipc/bindings";
  import { IS_MAC } from "$shared/platform";
  import { onDestroy, untrack } from "svelte";

  let { width, disabled = false }: { width: number; disabled?: boolean } = $props();
  let configuredRevision = claimSidebarResizeOwner();
  let nativeCapture = $state(false);
  type Drag = {
    pointerId: number;
    target: HTMLElement;
    startX: number;
    startWidth: number;
    liveColumn: boolean;
    previousCursor: string;
  };
  let drag = $state.raw<Drag | null>(null);
  let guide = $state<number | null>(null);
  let frame = 0;
  let pending = 0;
  let generation = 0;
  let guideRequested = false;
  // Native draws the guide over pages; the renderer line is only a fallback.
  let nativeGuide = $state(false);

  type Configuration = { width: number; enabled: boolean; revision: number; generation: number };
  let pendingConfiguration: Configuration | null = null;
  let configuring = false;
  function queueConfiguration(request: Configuration) {
    pendingConfiguration = request;
    if (!configuring) void configure();
  }
  async function configure() {
    configuring = true;
    try {
      while (pendingConfiguration) {
        const request = pendingConfiguration;
        pendingConfiguration = null;
        let installed = false;
        try {
          installed = await commands.sidebarResize(
            request.width,
            request.enabled,
            request.revision,
          );
        } catch {
          /* The DOM capture remains available when native setup fails. */
        }
        if (request.generation === generation) nativeCapture = request.enabled && installed;
      }
    } finally {
      configuring = false;
    }
  }
  $effect(() => {
    const current = ++generation;
    const value = width;
    const enabled = !disabled;
    configuredRevision = sidebarResizeRevision();
    if (enabled && sidebarResizeActive()) return;
    queueConfiguration({
      width: value,
      enabled,
      revision: configuredRevision,
      generation: current,
    });
  });

  function releaseDrag() {
    if (!drag) return;
    const { target, pointerId, previousCursor } = drag;
    // Releasing capture may dispatch lostpointercapture synchronously.
    drag = null;
    if (target.hasPointerCapture(pointerId)) target.releasePointerCapture(pointerId);
    if (frame !== 0) cancelAnimationFrame(frame);
    frame = 0;
    guide = null;
    if (guideRequested) void commands.sidebarResizeGuide(null).catch(() => {});
    guideRequested = false;
    nativeGuide = false;
    document.body.style.cursor = previousCursor;
  }
  $effect(() => {
    if (!sidebarResizeActive()) untrack(releaseDrag);
  });
  function handlePointerDown(event: PointerEvent) {
    if (drag || disabled || (nativeCapture && !isHidden()) || event.button !== 0) return;
    const target = event.currentTarget;
    if (!(target instanceof HTMLElement)) return;
    event.preventDefault();
    target.focus();
    try {
      target.setPointerCapture(event.pointerId);
    } catch {
      // The pointer can be gone by the time the handle takes focus.
      return;
    }
    drag = {
      pointerId: event.pointerId,
      target,
      startX: event.clientX,
      startWidth: width,
      liveColumn: IS_MAC && !isHidden() && width >= MIN_EXPANDED_WIDTH,
      previousCursor: document.body.style.cursor,
    };
    // Held for the whole drag, over tab rows and pages alike.
    document.body.style.cursor = "col-resize";
    beginSidebarResize(drag.liveColumn);
    updateGuide(width);
  }
  function updateGuide(value: number) {
    const active = drag;
    if (!active) return;
    if (isHidden()) {
      pending = Math.max(MIN_EXPANDED_WIDTH, Math.min(MAX_EXPANDED_WIDTH, value));
      if (IS_MAC) {
        applyDragWidth(pending);
        return;
      }
      // On Windows the card keeps its width while the guide moves; release
      // resizes it once, as the column does, and never snaps it to the rail.
    } else {
      pending = Math.max(COMPACT_WIDTH, Math.min(MAX_EXPANDED_WIDTH, value));
      // Preview where release lands, including the snap to the rail.
      const landing = resolveDragWidth(pending);
      pending = landing.mode === "hidden" ? COMPACT_WIDTH : landing.expanded;
      if (active.liveColumn) previewDragWidth(value);
    }
    guide = pending;
    if (frame !== 0) return;
    frame = requestAnimationFrame(() => {
      frame = 0;
      if (drag !== active || !sidebarResizeActive()) return;
      guideRequested = true;
      void commands.sidebarResizeGuide(pending).then(
        (drawn) => {
          if (drag === active) nativeGuide = drawn;
        },
        () => {},
      );
    });
  }
  function handlePointerMove(event: PointerEvent) {
    if (drag?.pointerId === event.pointerId && sidebarResizeActive())
      updateGuide(drag.startWidth + event.clientX - drag.startX);
  }
  function endPointerResize(event: PointerEvent) {
    if (drag?.pointerId !== event.pointerId) return;
    const requested = drag.startWidth + event.clientX - drag.startX;
    releaseDrag();
    finishSidebarResize(requested);
  }
  function cancelPointerResize(event?: PointerEvent) {
    if (!drag || (event && event.pointerId !== drag.pointerId)) return;
    releaseDrag();
    cancelSidebarResize();
  }
  function handleKeydown(event: KeyboardEvent) {
    if (event.key === "Escape" && drag) {
      event.preventDefault();
      cancelPointerResize();
      return;
    }
    if (disabled) return;
    const delta = event.shiftKey ? 24 : 8;
    if (event.key === "ArrowLeft") {
      event.preventDefault();
      applyDragWidth(width - delta);
    } else if (event.key === "ArrowRight") {
      event.preventDefault();
      applyDragWidth(width + delta);
    } else if (event.key === "Home") {
      event.preventDefault();
      applyDragWidth(MIN_EXPANDED_WIDTH);
    } else if (event.key === "End") {
      event.preventDefault();
      applyDragWidth(MAX_EXPANDED_WIDTH);
    }
  }
  onDestroy(() => {
    generation++;
    if (drag) cancelPointerResize();
    else if (configuredRevision === sidebarResizeRevision()) cancelSidebarResize();
    // The latest revision, not the one this handle last configured: opening a
    // tool advances it as the handle leaves, and native refuses a stale one,
    // which left the guide live at the old edge, inside the tool's panel.
    queueConfiguration({ width, enabled: false, revision: sidebarResizeRevision(), generation });
  });
</script>

<svelte:window
  onblur={() => cancelPointerResize()}
  onresize={() => {
    // Following the column changes the chrome WebView's own viewport.
    if (!drag?.liveColumn) cancelPointerResize();
  }}
/>
<!-- svelte-ignore a11y_no_noninteractive_tabindex, a11y_no_noninteractive_element_interactions -->
<div
  role="separator"
  aria-label="Resize sidebar"
  aria-orientation="vertical"
  data-tauri-drag-region="false"
  aria-valuemin={isHidden() ? MIN_EXPANDED_WIDTH : COMPACT_WIDTH}
  aria-valuemax={MAX_EXPANDED_WIDTH}
  aria-valuenow={width}
  aria-disabled={disabled}
  tabindex={disabled ? -1 : 0}
  class={[
    // Mostly in the gap beside the column, as the native target on macOS,
    // so the tab list's edge and scrollbar stay usable.
    "group absolute inset-y-0 z-20 w-2 cursor-col-resize touch-none outline-none",
    // On the hidden card it stays over the card's own padding, which is all
    // the card there is to hold: past its edge is the page.
    isHidden() ? "right-0" : "-right-1.5",
    // The native control owns the pointer beside the column, so the tab
    // list's edge stays usable. The card's padding stays held here as well:
    // a press that native missed must never fall through to dragging the window.
    nativeCapture && !isHidden() && "pointer-events-none",
  ]}
  onpointerdown={handlePointerDown}
  onpointermove={handlePointerMove}
  onpointerup={endPointerResize}
  onpointercancel={cancelPointerResize}
  onlostpointercapture={cancelPointerResize}
  onkeydown={handleKeydown}
>
  {#if !disabled}<span
      aria-hidden="true"
      class={[
        "absolute top-1/2 right-1.5 h-7 w-0.5 -translate-y-1/2 rounded-full bg-transparent group-focus-visible:bg-accent",
        (!nativeCapture || isHidden()) && "group-hover:bg-text-muted",
      ]}
    ></span>{/if}
</div>
{#if drag && guide !== null && !nativeGuide}
  <!-- A renderer-only fallback stays inside chrome; page-overlapping guides are native. -->
  <span
    aria-hidden="true"
    class="pointer-events-none absolute inset-y-0 z-20 w-0.5 bg-accent"
    style:left={`${(drag.liveColumn ? guide : Math.min(drag.startWidth, guide)) - 2}px`}
  ></span>
{/if}
