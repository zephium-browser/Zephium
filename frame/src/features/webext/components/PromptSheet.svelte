<script lang="ts">
  import type { Snippet } from "svelte";
  import { preferences } from "$domain/preferences";
  import {
    COMPACT_WIDTH,
    effectiveWidth,
    expandBriefly,
    hasPanel,
  } from "$session/sidebar-mode.svelte";

  let {
    labelledby,
    describedby,
    children,
  }: { labelledby: string; describedby: string; children: Snippet } = $props();

  const INSET = 8;
  let topBar = $derived(preferences.value("ui.tab-layout") === "horizontal");
  let beside = $derived(hasPanel());
  let card = $state<HTMLDivElement>();

  // The page is a native view drawn over the window, so a prompt in the
  // middle of it would sit underneath. In the sidebar shapes it belongs to
  // the sidebar column instead: at rail width the full column opens for it
  // and folds away after, and beside an open tool it covers the tool's panel.
  // The top bar has no column, so there it is a centered window modal and
  // the browser takes the pages off the stage while it shows.
  $effect(() => {
    if (topBar || beside) return;
    return expandBriefly();
  });

  // A live layout switch replaces the sheet; keep keyboard focus inside it.
  // On first mount the prompt's own button already took focus, so this only
  // catches a sheet that appears without one or is swapped in by a switch.
  $effect(() => {
    void topBar;
    queueMicrotask(() => {
      if (card && !card.contains(document.activeElement)) card.focus();
    });
  });

  const left = $derived(beside ? COMPACT_WIDTH + INSET : INSET);
  const width = $derived(Math.max(effectiveWidth() - left - INSET, 220));
</script>

{#if topBar}
  <div class="prompt-backdrop" aria-hidden="true"></div>
  <div
    bind:this={card}
    role="alertdialog"
    aria-modal="true"
    aria-labelledby={labelledby}
    aria-describedby={describedby}
    tabindex="-1"
    class="sheet prompt-sheet modal"
  >
    {@render children()}
  </div>
{:else}
  <div
    bind:this={card}
    role="alertdialog"
    aria-modal="true"
    aria-labelledby={labelledby}
    aria-describedby={describedby}
    tabindex="-1"
    class="sheet prompt-sheet sidebar-sheet"
    style:left={`${left}px`}
    style:width={`${width}px`}
  >
    {@render children()}
  </div>
{/if}

<style>
  /* As under the column's own menus, what the prompt lies over steps back
     and holds still; a veil would stop at the column's edge, short of the
     page and the window's frame. */
  :global(body:has(.prompt-sheet.sidebar-sheet) .sidebar-browser-column > *) {
    opacity: 0.18;
    pointer-events: none;
    transition: opacity var(--motion-base) var(--ease-out);
  }

  .sheet {
    position: fixed;
    top: 50%;
    translate: 0 -50%;
    z-index: 51;
    box-sizing: border-box;
    max-height: calc(100vh - 56px);
    overflow-y: auto;
    padding: 16px;
    border: 1px solid var(--color-border-strong);
    border-radius: var(--radius-panel);
    background: var(--color-raised);
    box-shadow: var(--shadow-overlay);
    text-align: start;
    animation: sheet-in var(--motion-slow) var(--ease-out) both;
  }

  .prompt-backdrop {
    position: fixed;
    inset: 0;
    z-index: 50;
    background: color-mix(in srgb, var(--color-canvas) 80%, transparent);
  }

  .sheet.modal {
    left: 50%;
    translate: -50% -50%;
    width: min(360px, calc(100vw - 32px));
    max-height: calc(100vh - 32px);
  }

  .sheet:focus {
    outline: none;
  }

  @keyframes sheet-in {
    from {
      opacity: 0;
      scale: 0.97;
    }
  }

  @media (prefers-reduced-motion: reduce) {
    .sheet {
      animation: none;
    }
  }
</style>
