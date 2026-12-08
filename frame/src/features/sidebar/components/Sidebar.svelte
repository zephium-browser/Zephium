<script lang="ts">
  import * as attention from "$session/attention.svelte";
  import * as m from "$shared/i18n/messages";
  import type { Snippet } from "svelte";
  import { IS_WINDOWS } from "$shared/platform";
  import * as motion from "$session/motion.svelte";
  import { surface as browserPage } from "$domain/surface";
  import { tabs } from "$domain/tabs";
  import * as tools from "$session/tools.svelte";
  import { tick, untrack } from "svelte";
  import {
    COMPACT_WIDTH,
    effectiveWidth,
    expanded,
    fullColumnShown,
    holdShown,
    holdTool,
    isCompact,
    isHidden,
    sidebarResizeActive,
    sidebarResizeSettlement,
    setMode,
    toggleMode,
  } from "$session/sidebar-mode.svelte";
  import { commands } from "$shared/ipc/bindings";
  import { uiCommands as ui } from "$domain/ui-commands";
  import SidebarHeader from "./SidebarHeader.svelte";
  import * as shapeMorph from "../lib/shape-morph";
  import { duration, easing, reducedMotion } from "$shared/lib/motion";
  import SidebarResizeHandle from "./SidebarResizeHandle.svelte";
  import ToolPanel from "./ToolPanel.svelte";
  import IconButton from "$shared/ui/IconButton";
  import { ArrowLeft02Icon } from "@hugeicons/core-free-icons";

  let {
    settingsNavigation,
    toolPanel,
    browserBody,
    dock,
    tools: toolButtons,
    profile,
    spaces,
  }: {
    settingsNavigation: Snippet;
    toolPanel: Snippet<[tools.ToolKind]>;
    /** The sidebar's body, or folded, its essentials as icons down the toolbar. */
    browserBody: Snippet<[boolean]>;
    /** The kept apps and the space switcher, or folded, the kept apps as icons. */
    dock: Snippet<[boolean]>;
    /** The toolbar's tools, at its head. */
    tools?: Snippet;
    /** The profile button, at the toolbar's foot. */
    profile?: Snippet;
    /** The space switcher, at the head of the window's top row. */
    spaces?: Snippet;
  } = $props();
  let settings = $derived(browserPage.currentPage() === "settings");
  let tool = $derived(tools.activeTool());
  let navigating = $derived(settings);
  let paneled = $derived(settings);
  // A tool in full keeps the column as Work does, as the rail beside it;
  // put away, the column stays put away.
  let railed = $derived(!fullColumnShown() && browserPage.toolPage() && !isHidden());
  // An open tool takes the sidebar's place, and the sidebar folds into the toolbar.
  let toolOpen = $derived(tool !== null && !settings);
  let compact = $derived(!fullColumnShown() && (railed || isCompact() || toolOpen));
  // The left side widens to the tool's own width when it needs more than the sidebar had.
  $effect(() => {
    holdTool(toolOpen && tool !== null ? Math.max(expanded(), tools.panelWidth(tool)) : null);
  });
  $effect(() => () => holdTool(null));
  // Work's rail and Settings' sections want the column in view; a tool opened
  // while the column is put away comes out on the card instead.
  $effect(() => {
    holdShown(navigating);
  });

  // Hidden, the column waits off to the side, beneath the page, and comes
  // over it as a card as the pointer reaches the window's left edge. The
  // page's own view takes the pointer there, so native watches the edge.
  let hidden = $derived(isHidden());
  // A page hides the column by sliding over it, so the column keeps its
  // shape until it is covered and only then becomes the card; anything the
  // chrome draws itself has nothing to slide, and lets the column go at once.
  let overPage = $derived(
    browserPage.currentPage() === null && !!tabs.activeTab()?.url && !tabs.activeTab()?.loading,
  );
  let away = $state(isHidden());
  let handing = $state<"solid" | "fading" | null>(null);
  let covering = $state(false);
  /** How long past the slide's own length native's page may still be on its
   *  way: it sets off once the layout has crossed to native and back. */
  const ARRIVAL_MARGIN_MS = 120;
  // What the chrome draws beside the column has no native slide, so the
  // column and it move as one instead: the column pushed out as the new tab
  // takes its room, or drawn back in as it gives it up.
  let leaving = $state<DOMRect | null>(null);
  const beside = () =>
    document.querySelector<HTMLElement>("[data-zephium-new-tab], .internal-stage");
  const pushTiming = () => ({
    duration: duration("page"),
    easing:
      getComputedStyle(document.documentElement).getPropertyValue("--ease-emphasized").trim() ||
      "ease-out",
  });
  $effect(() => {
    if (!hidden && untrack(() => away && peeking && overPage && !reducedMotion())) {
      // Shown from the card, the card is the column at once, its window
      // controls with it, while native slides the page out from beside it;
      // the card's frost fades into the column's own material on the way.
      handing = "solid";
      away = false;
      let frame = requestAnimationFrame(() => {
        frame = 0;
        handing = "fading";
      });
      const faded = setTimeout(() => (handing = null), duration("page"));
      return () => {
        cancelAnimationFrame(frame);
        clearTimeout(faded);
        handing = null;
      };
    }
    if (!hidden) {
      const main = untrack(() => away && !overPage && !reducedMotion()) ? beside() : null;
      const before = main?.getBoundingClientRect().left;
      away = false;
      if (main && before !== undefined)
        void tick().then(() => {
          if (!aside || isHidden()) return;
          const timing = pushTiming();
          const shift = before - main.getBoundingClientRect().left;
          main.animate([{ translate: `${shift}px 0` }, { translate: "0 0" }], timing);
          const reach = aside.getBoundingClientRect().right;
          aside.animate([{ translate: `${-reach}px 0` }, { translate: "0 0" }], timing);
        });
      return;
    }
    if (untrack(() => away)) return;
    if (reducedMotion()) {
      away = true;
      return;
    }
    if (!untrack(() => overPage)) {
      const main = beside();
      const rect = aside?.getBoundingClientRect();
      if (!main || !rect) {
        away = true;
        return;
      }
      const before = main.getBoundingClientRect().left;
      leaving = rect;
      let pushed: Animation | undefined;
      let slid: Animation | undefined;
      void tick().then(() => {
        if (!aside || !leaving) return;
        const timing = pushTiming();
        const shift = before - main.getBoundingClientRect().left;
        slid = main.animate([{ translate: `${shift}px 0` }, { translate: "0 0" }], timing);
        pushed = aside.animate([{ translate: "0 0" }, { translate: `${-rect.right}px 0` }], {
          ...timing,
          fill: "forwards",
        });
        pushed.finished.then(
          () => {
            away = true;
            leaving = null;
            pushed?.cancel();
          },
          () => {},
        );
      });
      return () => {
        pushed?.cancel();
        slid?.cancel();
        leaving = null;
      };
    }
    // Native's slide sets off a moment after this one is asked for, so the
    // column waits until the page has surely covered it: let go before, its
    // last uncovered strip, the toolbar's first icons, blinks out.
    // What the page has yet to cover fades as it goes, so no icon is left
    // standing alone in the last strip.
    covering = true;
    const covered = setTimeout(
      () => {
        covering = false;
        away = true;
      },
      duration("page") + ARRIVAL_MARGIN_MS,
    );
    return () => {
      clearTimeout(covered);
      covering = false;
    };
  });
  // The column becomes the card already out of sight: only from the next
  // frame on does the card slide, so it never crosses the window's gutter.
  let armed = $state(false);
  $effect(() => {
    if (!away) {
      armed = false;
      return;
    }
    let live = true;
    requestAnimationFrame(() => requestAnimationFrame(() => live && (armed = true)));
    return () => {
      live = false;
    };
  });
  let aside = $state<HTMLElement>();
  let peeking = $state(false);
  // An outstanding native raise outlives the card's closing animation.
  let chromeRaised = false;
  let peekGeneration = 0;
  let atEdge = false;
  /** Native follows the pointer over the card too, which the card's own
   *  events miss while another app has the keyboard. */
  let overCard = false;
  /** Windows cannot blend the chrome over a page, so it cuts the chrome to
   *  the card, and the cut follows the card as it slides: a little behind it
   *  on the way in and a little ahead on the way out, so nothing past the
   *  card is ever uncovered. */
  const CUT_TO_CARD = IS_WINDOWS;
  /** About two display frames: how far the cut keeps behind or ahead. */
  const CUT_LEAD_MS = 34;
  const slides = () => !reducedMotion();
  /** Once out, the card stays a moment whatever the pointer does: it is
   *  still arriving, and a hand settling onto it should not send it back. */
  const SETTLE_MS = 520;
  /** Leaving the card gives it a moment: a pointer overshooting its edge
   *  and coming straight back should not see it go and return. */
  const LINGER_MS = 280;
  let opened = 0;
  let linger: ReturnType<typeof setTimeout> | undefined;
  let lowered: ReturnType<typeof setTimeout> | undefined;
  function lowerChrome(slide = false) {
    if (!chromeRaised) return;
    chromeRaised = false;
    void commands.sidebarPeek(false, false, slide);
  }
  function endPeek() {
    peekGeneration++;
    clearTimeout(linger);
    clearTimeout(lowered);
    lowered = undefined;
    lowerChrome();
    peeking = false;
  }
  function peek() {
    const generation = ++peekGeneration;
    clearTimeout(linger);
    clearTimeout(lowered);
    lowered = undefined;
    if (!peeking) opened = performance.now();
    if (peeking) {
      chromeRaised = true;
      void commands.sidebarPeek(true, true, slides());
      return;
    }
    if (CUT_TO_CARD) {
      // The card sets off first, so the cut never runs ahead of it.
      peeking = true;
      requestAnimationFrame(() =>
        requestAnimationFrame(() => {
          if (generation === peekGeneration && away && peeking) {
            chromeRaised = true;
            void commands.sidebarPeek(true, true, slides());
          }
        }),
      );
      return;
    }
    // Native stacks the chrome over the page before the card slides in, so
    // the slide is seen from its first frame.
    chromeRaised = true;
    void commands.sidebarPeek(true, true, false).then(() =>
      requestAnimationFrame(() => {
        if (generation === peekGeneration && away) peeking = true;
      }),
    );
  }
  /** Something in the card still needs it: a field being typed in, an open
   *  panel, a drag, or a question or download that brought it out. */
  const needed = () => {
    if (!aside || sidebarResizeActive() || attention.wanted()) return !!aside;
    const active = document.activeElement;
    const focused =
      document.hasFocus() &&
      active instanceof HTMLElement &&
      aside.contains(active) &&
      (active instanceof HTMLInputElement || active.matches(":focus-visible"));
    const openPanel = !!aside.querySelector(
      '.ui-disclosure-panel[data-open="true"], .capture[data-open="true"]',
    );
    return focused || openPanel || tool !== null;
  };
  function release() {
    clearTimeout(linger);
    const settling = Math.max(0, opened + SETTLE_MS - performance.now());
    linger = setTimeout(
      () => {
        if (pointerIn || atEdge || overCard || needed()) return;
        if (CUT_TO_CARD) {
          // The cut sets off first, so the card never runs past it.
          lowerChrome(slides());
          lowered = setTimeout(() => {
            peeking = false;
            lowered = setTimeout(() => (lowered = undefined), duration("page"));
          }, CUT_LEAD_MS);
          return;
        }
        peeking = false;
        // The controls go as the card starts to; the chrome goes back beneath
        // the page once the card has slid away.
        void commands.sidebarPeek(true, false, false);
        lowered = setTimeout(() => {
          lowered = undefined;
          lowerChrome();
        }, duration("page"));
      },
      Math.max(LINGER_MS, settling),
    );
  }
  $effect(() => {
    const edge = (event: Event) => {
      if (!(event instanceof CustomEvent) || typeof event.detail?.near !== "boolean") return;
      atEdge = event.detail.near;
      overCard = event.detail.over === true;
      if (!away) return;
      if (atEdge) peek();
      else if (peeking && !pointerIn && !overCard) release();
    };
    window.addEventListener("zephium:sidebar-edge", edge);
    return () => window.removeEventListener("zephium:sidebar-edge", edge);
  });
  // A tool opened while the column is put away brings the card out, and the
  // card stays beside the panel for as long as the panel is open.
  $effect(() => {
    const open = tool !== null;
    if (!away) return;
    untrack(() => {
      if (open) peek();
      else if (peeking && !pointerIn && !atEdge) release();
    });
  });
  $effect(() => {
    const wanted = attention.wanted();
    if (!away) return;
    untrack(() => {
      if (wanted) peek();
      else if (peeking && !pointerIn && !atEdge) release();
    });
  });
  $effect(() => {
    const resizing = sidebarResizeActive();
    untrack(() => {
      if (!resizing && away && peeking && !pointerIn && !atEdge) release();
    });
  });
  $effect(() => {
    if (away) return;
    untrack(endPeek);
  });
  $effect(() => {
    window.addEventListener("pagehide", endPeek);
    return () => {
      window.removeEventListener("pagehide", endPeek);
      endPeek();
    };
  });

  // A change of shape is one continuous change: every mark travels from the
  // old shape into the new one while native slides the page to match. Not
  // on the first shape, which launch brings in with its own cascade.
  let columns = $state<HTMLElement>();
  let shown: boolean | null = null;
  let morph: ReturnType<typeof shapeMorph.capture> = null;
  let toolMoved = false;
  // While the shape changes, the column's width travels with the page
  // instead of jumping, and its contents hold their final width so only the
  // space beside them moves. A resize guide commits its width immediately on release.
  let reshaping = $state(false);
  let resizeSettling = $state(false);
  let observedResizeSettlement = sidebarResizeSettlement();
  // The header only fades in when it is the other header, not merely beside
  // a column that changed (a tool opening keeps the same header).
  let headerCompact = $derived(compact && !paneled && !toolOpen);
  let headerFresh = $state(false);
  let shownHeader: boolean | null = null;
  let shownTool: boolean | null = null;
  let reshaped: ReturnType<typeof setTimeout> | undefined;
  $effect(() => () => clearTimeout(reshaped));
  $effect.pre(() => {
    const next = compact;
    const head = headerCompact;
    const widened = toolOpen;
    const settlement = sidebarResizeSettlement();
    untrack(() => {
      // A drag that only changes the width lands at once; one that snaps the
      // column to the other shape travels like any change of shape, since
      // native slides the page with it.
      if (settlement !== observedResizeSettlement && (shown === null || shown === next)) {
        observedResizeSettlement = settlement;
        resizeSettling = true;
        queueMicrotask(() => {
          if (observedResizeSettlement === settlement) resizeSettling = false;
        });
        // A page travels to the column's new edge natively; what the chrome
        // draws beside it travels there the same way.
        const main = !overPage && !reducedMotion() ? beside() : null;
        const before = main?.getBoundingClientRect().left;
        if (main && before !== undefined)
          void tick().then(() => {
            const shift = before - main.getBoundingClientRect().left;
            if (Math.abs(shift) >= 0.5)
              main.animate([{ translate: `${shift}px 0` }, { translate: "0 0" }], pushTiming());
          });
        morph = null;
        reshaping = false;
        headerFresh = false;
        clearTimeout(reshaped);
        shown = next;
        shownHeader = head;
        return;
      }
      observedResizeSettlement = settlement;
      const headChanged = shownHeader !== null && shownHeader !== head;
      shownHeader = head;
      const toolChanged = shownTool !== null && shownTool !== widened;
      shownTool = widened;
      if (shown === null || (shown === next && !toolChanged)) return;
      // A tool taking the sidebar's place, or giving it back, is one move:
      // what arrives fades in whole. Only the sidebar's own change between
      // the list and icons carries its marks across.
      toolMoved = toolChanged;
      if (shown !== next && !toolChanged) morph = shapeMorph.capture(columns);
      if (reducedMotion()) return;
      reshaping = true;
      headerFresh = headChanged;
      clearTimeout(reshaped);
      reshaped = setTimeout(
        () => {
          reshaping = false;
          headerFresh = false;
        },
        duration("page") + 40,
      );
    });
  });
  $effect(() => {
    const next = compact;
    const widened = toolOpen;
    untrack(() => {
      if (toolMoved && shown !== next) arrive(widened);
      else if (shown !== null && shown !== next) shapeMorph.play(morph);
      toolMoved = false;
      morph = null;
      shown = next;
    });
  });
  /** The part of the left side that a tool's coming or going brought in. The
   *  tool's own view fades in with its panel. */
  function arrive(opening: boolean) {
    const parts = columns?.querySelectorAll<HTMLElement>(
      opening
        ? ".toolbar-back, .toolbar-rule, .toolbar-rail"
        : ".sidebar-browser-column > .side, .toolbar > .tool-strip, .toolbar > .profile",
    );
    for (const part of parts ?? [])
      part.animate([{ opacity: 0 }, { opacity: 1 }], {
        duration: duration(reducedMotion() ? "fast" : "base"),
        easing: easing("out"),
        fill: "backwards",
      });
  }
  let width = $derived(railed ? COMPACT_WIDTH : effectiveWidth());
  // With the desk in front there is no page for back, forward or reload to act on.
  let deskInFront = $derived(
    tabs.homeOn() && !!tabs.activeTab()?.home && browserPage.currentPage() === null,
  );
  // Icons only, as the person's own width, offers the way back to the full side.
  let chosenCompact = $derived(isCompact() && !railed && !fullColumnShown());

  // Dispatch runs untracked and behind a sequence guard. Handlers read the
  // state they mutate (the sidebar shape, the tab projection), so a tracked
  // effect would subscribe to its own writes and re-fire on the same command,
  // which made the collapsed menu's Compact Mode toggle immediately undo
  // itself.
  // Whether the pointer is over the column, for what shows only while it is.
  // Tracked rather than left to :hover, which a move straight onto a page's
  // own view can leave standing; leaving the document or the window losing
  // focus ends it too.
  let pointerIn = $state(false);
  function entered() {
    pointerIn = true;
    // Back on the card as it leaves, it comes back.
    if (away && !peeking && lowered !== undefined) peek();
    else if (away) clearTimeout(linger);
  }
  $effect(() => {
    // Leaving the window lets the card go too, wherever it was left from.
    const out = () => {
      pointerIn = false;
      atEdge = false;
      overCard = false;
      if (away && peeking) release();
    };
    document.documentElement.addEventListener("mouseleave", out);
    window.addEventListener("blur", out);
    return () => {
      document.documentElement.removeEventListener("mouseleave", out);
      window.removeEventListener("blur", out);
    };
  });

  let handledCommand = 0;
  $effect(() => {
    const command = ui.uiCommand();
    if (command.seq === 0 || command.seq === handledCommand) return;
    handledCommand = command.seq;

    // Changed after this pass rather than inside it, as a click would: a
    // shape changed mid-pass re-renders before the old shape is measured,
    // so nothing could travel from it.
    if (command.id === "sidebar.toggleCompact") queueMicrotask(toggleShape);
  });

  /** Long enough for the column to go and come back as the card. */
  const HIDING_SHOWN_MS = 1600;

  function toggleShape() {
    toggleMode();
    // Put away from its own button, the column comes straight back as the
    // card it now is, and leaves with the pointer as any card does.
    if (isHidden()) attention.pulse(HIDING_SHOWN_MS);
  }
</script>

<aside
  bind:this={aside}
  data-hidden={away || undefined}
  data-peek={(away && peeking) || undefined}
  data-armed={(away && armed) || undefined}
  data-cut={CUT_TO_CARD || undefined}
  data-leaving={leaving ? true : undefined}
  style:left={leaving ? `${leaving.left}px` : undefined}
  style:top={leaving ? `${leaving.top}px` : undefined}
  style:height={leaving ? `${leaving.height}px` : undefined}
  data-handing={handing ?? undefined}
  data-covering={covering || undefined}
  data-tauri-drag-region="deep"
  aria-label={m.ui_browser_sidebar()}
  style:width={`${width}px`}
  style:--sidebar-width={`${width}px`}
  data-menu-material={IS_WINDOWS && !settings ? "opaque" : undefined}
  data-reshaping={reshaping}
  data-sidebar-resize-settling={resizeSettling}
  data-header-fresh={headerFresh}
  data-pointer-in={pointerIn || attention.wanted()}
  onpointerenter={entered}
  onpointermove={() => {
    // An arrival from the page's own view, or while another window had the
    // keyboard, can come without an enter; the first move inside counts.
    if (!pointerIn) entered();
  }}
  onpointerleave={() => {
    pointerIn = false;
    if (away && peeking) release();
  }}
  onfocusout={(event: FocusEvent) => {
    const next = event.relatedTarget;
    if (!away || !peeking) return;
    if (!(next instanceof Node) || !aside || !aside.contains(next)) release();
  }}
  class="browser-sidebar relative flex shrink-0 flex-col text-text select-none"
>
  {#if !navigating && !railed}<SidebarResizeHandle {width} disabled={reshaping} />{/if}
  <!-- Settings runs the column's full height under the lights' row. -->
  {#if !settings}<SidebarHeader
      compact={headerCompact}
      ontoggle={toggleShape}
      pageControls={!railed && !deskInFront}
      onexpand={chosenCompact ? () => setMode("default") : undefined}
      {spaces}
    />{/if}
  <div
    bind:this={columns}
    class="sidebar-columns"
    data-glide-host
    data-launch={motion.launchState()}
  >
    <!-- Kept, unseen, while Settings has the column: back from Settings, every
         row is already drawn for native to find. -->
    {#key compact}<div
        class="sidebar-browser-column"
        data-folded={compact || undefined}
        hidden={settings}
        inert={settings}
      >
        <div class="toolbar" data-tauri-drag-region>
          <!-- An open tool has the sidebar's place: the other tools step aside
               for the way back, and the column keeps the pages and kept apps. -->
          {#if toolOpen}<span class="toolbar-back"
              ><IconButton
                icon={ArrowLeft02Icon}
                label={m.ui_back()}
                shortcut="Esc"
                size={17}
                buttonSize={34}
                onclick={() => tools.close()}
              /></span
            >{:else}{@render toolButtons?.()}{/if}
          {#if compact}<span class="toolbar-rule" aria-hidden="true"></span>
            <div class="toolbar-rail">
              {@render browserBody(true)}
              {@render dock(true)}
            </div>{:else}<span class="toolbar-gap" data-tauri-drag-region aria-hidden="true"
            ></span>{/if}
          {#if !toolOpen}{@render profile?.()}{/if}
        </div>
        {#if !compact}<div class="side">
            {@render browserBody(false)}
            {@render dock(false)}
          </div>{/if}
      </div>{/key}
    {#if settings}<div class="sidebar-settings-column">
        <div class="sidebar-tool-host sidebar-sheet" data-sheet="settings">
          {@render settingsNavigation()}
        </div>
      </div>{:else}<ToolPanel
        overPage={browserPage.currentPage() === null && !!tabs.activeTab()?.url && !deskInFront}
        children={toolPanel}
      />{/if}
  </div>
</aside>

<style>
  .browser-sidebar {
    --row-sidebar: 32px;
    --sidebar-row-gap: 2px;
    --dock-tile: 36px;
  }

  /* The toolbar and the sidebar beside it, one sheet of the window's material. */
  .sidebar-browser-column {
    flex-direction: row;
    gap: 8px;
  }

  .sidebar-browser-column[hidden] {
    display: none;
  }

  .sidebar-browser-column[data-folded] {
    flex: none;
  }

  .toolbar {
    display: flex;
    flex: none;
    flex-direction: column;
    align-items: center;
    gap: 6px;
    inline-size: 48px;
    min-block-size: 0;
    padding-block: 2px var(--sidebar-inset);
  }

  .toolbar-back {
    display: grid;
    flex: none;
    color: var(--color-muted);
  }

  .toolbar-gap {
    flex: 1;
    align-self: stretch;
  }

  .toolbar-rule {
    flex: none;
    inline-size: 20px;
    block-size: 1px;
    margin-block: 4px 2px;
    border-radius: var(--radius-capsule);
    background: var(--color-border);
  }

  /* Folded, the sidebar's essentials: the desk, the pages, the kept apps. */
  .toolbar-rail {
    display: flex;
    flex: 1;
    flex-direction: column;
    align-items: center;
    inline-size: 100%;
    min-block-size: 0;
  }

  .side,
  .sidebar-settings-column {
    display: flex;
    flex: 1;
    flex-direction: column;
    min-inline-size: 0;
    min-block-size: 0;
  }

  /* A panel open in the column (the space switcher, the tray on the address,
     the profile's stack) is the one thing to read: whatever it lies over
     steps back under it, and comes forward again when it closes. */
  :global([data-under-panel]) {
    transition: opacity var(--motion-base) var(--ease-out);
  }

  :global(
    .browser-sidebar:has(.sidebar-softens[data-open="true"])
      [data-under-panel]:not(:has(.sidebar-softens[data-open="true"]))
  ) {
    opacity: 0.18;
  }

  @media (prefers-reduced-motion: reduce) {
    :global([data-under-panel]) {
      transition: none;
    }
  }

  /* A stack opened from the rail spills over the page beside it, so the
     column rises over that page for as long as it is open. */
  .browser-sidebar:not([data-hidden]):has(:global(.ui-disclosure-panel[data-open="true"])) {
    z-index: 2;
  }

  /* Hidden, the column is a card that waits beside the window and slides
     over the page: a solid sheet of the window's own colour with its own
     edge, so bringing it out costs one transform. */
  .browser-sidebar[data-hidden] {
    position: absolute;
    inset-block: 8px;
    inset-inline-start: 8px;
    z-index: 30;

    /* The window's own gutter stands round the column when it is in view;
       out over the page, the card keeps that room inside its edge. */
    box-sizing: content-box;
    padding-inline: 8px;
    padding-block-end: 8px;
    border-radius: var(--content-radius);
    background: var(--sidebar-card);
    box-shadow: var(--shadow-overlay);
    translate: calc(-100% - 24px) 0;
  }

  /* On its way out beside the new tab: where it stood, out of the row. */
  .browser-sidebar[data-leaving] {
    position: fixed;
    z-index: 30;
  }

  .browser-sidebar[data-hidden][data-armed] {
    transition: translate var(--motion-page) var(--ease-emphasized);
  }

  /* Cut to, the card wears the corners Windows gives its pages, so its own
     lie over theirs exactly. */
  .browser-sidebar[data-hidden][data-cut] {
    border-radius: var(--content-radius-windows);
  }

  .browser-sidebar[data-hidden][data-peek] {
    translate: 0 0;
  }

  /* Hidden over a page, the column's contents fade while the page covers
     them, gone by the time it is all but covered. */
  .browser-sidebar[data-covering] > :global(*) {
    opacity: 0;
    transition: opacity calc(var(--motion-page) * 0.6) var(--ease-out);
  }

  /* Handed over from the card, the column lets the card's sheet go as the
     page slides out from beside it, down to the window's own material. */
  .browser-sidebar[data-handing] {
    isolation: isolate;
  }

  .browser-sidebar[data-handing]::before {
    content: "";
    position: absolute;
    inset: 0;
    z-index: -1;
    border-radius: var(--content-radius);
    background: var(--sidebar-card);
    pointer-events: none;
    transition: opacity var(--motion-page) var(--ease-out);
  }

  .browser-sidebar[data-handing="fading"]::before {
    opacity: 0;
  }

  /* Out over the page, the card draws its own edge: a hairline inside its
     corners, so it reads clearly against a page as light as it is. */
  .browser-sidebar[data-hidden]::after {
    content: "";
    position: absolute;
    inset: 0;
    border-radius: inherit;
    box-shadow: inset 0 0 0 1px var(--sidebar-card-edge);
    pointer-events: none;
  }

  @media (prefers-reduced-motion: reduce) {
    .browser-sidebar[data-hidden][data-armed] {
      transition: none;
    }
  }
</style>
