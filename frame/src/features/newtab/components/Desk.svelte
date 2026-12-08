<script lang="ts">
  import { isComposing } from "$shared/lib/keyboard";
  import { untrack, type Snippet } from "svelte";
  import type { Rect, Viewport } from "$shared/canvas";
  import * as m from "$shared/i18n/messages";
  import { IS_MAC } from "$shared/platform";
  import { fade } from "svelte/transition";
  import { duration, reducedMotion } from "$shared/lib/motion";
  const loadDay = () => import("./DeskDay.svelte");
  const loadRest = () => import("./DeskRest.svelte");
  import DeskGround from "./DeskGround.svelte";
  import { fieldWidth as fieldWidthFor, type FieldAsk, type FieldMode } from "../lib/field";
  import type { DeskStage } from "../lib/desk";
  import type { DayFact, DayFacts } from "../lib/day";
  import { groundPath, type Notch } from "../lib/ground";

  let {
    search,
    canvas,
    docked = false,
    known = true,
    fresh = false,
    agentRefusal = m.desk_agent_not_yet(),
    incognito = false,
    facts = null,
    onfact,
    away = false,
  }: {
    /** The one field, told whether it asks the agent. */
    search: Snippet<[FieldAsk]>;
    /** Another field stands over the window, so this one steps back. */
    away?: boolean;
    /** What is on the desk, inset from the field's band. */
    canvas?: Snippet<[DeskStage]>;
    /** The desk has something on it. */
    docked?: boolean;
    /** What is on the desk has been read; until then, or when it cannot be, it never rests empty. */
    known?: boolean;
    /** The desk holds earlier days only: the day's words stand over their trail. */
    fresh?: boolean;
    /** Why the agent cannot take a request on this desk; null once it can. */
    agentRefusal?: string | null;
    /** A private window keeps nothing, and counts nothing. */
    incognito?: boolean;
    /** What the system can truly say about the day; the day's line is silent without it. */
    facts?: Readonly<DayFacts> | null;
    onfact?: (fact: DayFact) => void;
  } = $props();

  /** The notch the field stands in: the window's own material reaching down into the desk. */
  const NOTCH: Notch = { width: 560, height: 52, radius: 20, flare: 16 };
  /** The band at the top that moves the window. */
  const TOP = NOTCH.height;
  /** What rests on the desk keeps this far clear of the field's foot. */
  const FIELD_GAP = 12;
  /** The notch the desk's tools stand in, rising from the window's foot. */
  const FOOT = { height: 52, radius: 20, flare: 16, inset: 4, actions: 184 };

  let width = $state(0);
  let height = $state(0);
  let fieldWidth = $derived(fieldWidthFor(width));
  /** The field's own height: the notch grows down with its lines. */
  let barHeight = $state(NOTCH.height);
  const offered = $derived(agentRefusal === null);
  let notch = $derived<Notch>({
    ...NOTCH,
    width: fieldWidth,
    height: Math.max(NOTCH.height, Math.ceil(barHeight)),
  });
  let tools = $state.raw<Parameters<DeskStage["tools"]>[0]>(null);
  let toolsWidth = $state(0);
  let primaryWidth = $state(0);
  let rtl = $state(false);
  const footMargin = FOOT.flare + 8 + FOOT.inset;
  const toolsStart = $derived(
    Math.max(
      footMargin,
      Math.min((width - primaryWidth) / 2, width - footMargin - primaryWidth - FOOT.actions),
    ),
  );
  const toolsMax = $derived(Math.max(0, width - toolsStart - footMargin));
  let foot = $derived<(Notch & { center: number }) | null>(
    tools && toolsWidth > 0
      ? {
          width: toolsWidth + FOOT.inset * 2,
          height: FOOT.height,
          radius: FOOT.radius,
          flare: FOOT.flare,
          center: primaryWidth
            ? rtl
              ? width - toolsStart - toolsWidth / 2
              : toolsStart + toolsWidth / 2
            : width / 2,
        }
      : null,
  );
  let sheet = $derived(groundPath(width, height, notch, [], foot));
  function sizeTools(primary: number, rightToLeft: boolean) {
    primaryWidth = primary;
    rtl = rightToLeft;
  }
  let view = $state.raw<Viewport | null>(null);
  let work = $state.raw<Rect | null>(null);
  const stage: DeskStage = {
    // What rests on the desk stands clear of the field, however many lines it has grown to.
    get top() {
      return notch.height + FIELD_GAP;
    },
    enterAgent: () => ask.enter(),
    foot: 28,
    get rest() {
      return height > 0 ? Math.round(height * 0.34 + 156) : null;
    },
    onviewport(next) {
      if (view?.x !== next.x || view?.y !== next.y || view?.zoom !== next.zoom) view = next;
    },
    onwork(next) {
      if (
        work?.x !== next?.x ||
        work?.y !== next?.y ||
        work?.width !== next?.width ||
        work?.height !== next?.height
      )
        work = next;
    },
    tools(next) {
      tools = next;
      if (!next) primaryWidth = 0;
    },
  };
  let camera = $derived(canvas ? view : null);
  // A new desk is the new tab; the day's words stand over the trail of
  // earlier days until the person travels into it.
  let worded = $derived(!incognito && docked && fresh);
  const afar = (at: Viewport, of: Rect, start: number) =>
    Math.abs(of.y * at.zoom + at.y - start) + Math.abs(at.zoom - 1) * 1400;
  // Where the view stood sideways when it was last seen at rest.
  let restX = $state<number | null>(null);
  $effect(() => {
    const start = stage.rest;
    if (!fresh || !view || !work || start === null) restX = null;
    else if (untrack(() => restX) === null && afar(view, work, start) < 0.5) restX = view.x;
  });
  let near = $derived.by(() => {
    if (!docked) return 1;
    const start = stage.rest;
    if (!view || !work || start === null) return 0;
    const off = afar(view, work, start) + (restX === null ? 0 : Math.abs(view.x - restX));
    return Math.max(0, 1 - off / 140);
  });
  // The dots open round the field.
  let clear = $derived([
    {
      x: (width - fieldWidth) / 2,
      y: 0,
      width: fieldWidth,
      height: notch.height,
    },
  ]);

  let mode = $state<FieldMode>("search");
  // The agent being taken away never leaves the field asking it.
  $effect(() => {
    if (agentRefusal !== null) untrack(() => (mode = "search"));
  });
  const ask: FieldAsk = {
    get agent() {
      return mode === "agent";
    },
    get offered() {
      return agentRefusal === null;
    },
    get refusal() {
      return agentRefusal;
    },
    set: (next) => {
      if (next === "search" || agentRefusal === null) mode = next;
    },
    enter: () => {
      if (agentRefusal === null) mode = "agent";
    },
    leave: () => false,
  };
  /** ⌘/ (Ctrl+/ off macOS) in the field turns it between Search and Agent, while there is an agent. */
  function keydown(event: KeyboardEvent) {
    if (
      agentRefusal !== null ||
      event.key !== "/" ||
      event.shiftKey ||
      event.altKey ||
      !(IS_MAC ? event.metaKey && !event.ctrlKey : event.ctrlKey && !event.metaKey) ||
      isComposing(event)
    )
      return;
    event.preventDefault();
    mode = mode === "search" ? "agent" : "search";
  }
</script>

<!--
  The desk is its own sheet set into the window: the same material, a layer
  deeper, with the window reaching down into it as the notch the field
  stands in. What is on the desk lies on the sheet as a third layer.
-->
<section
  class="desk"
  aria-label={m.desk_name()}
  data-docked={docked}
  bind:clientWidth={width}
  bind:clientHeight={height}
>
  <div class="sheet" style:clip-path={sheet ? `path(evenodd, "${sheet}")` : undefined}>
    <DeskGround {clear} {camera} />
    {#if !docked && known && width > 0}<div
        class="rest"
        out:fade={{ duration: reducedMotion() ? 0 : duration("slow") }}
      >
        {#await loadRest() then { default: DeskRest }}<DeskRest
            {width}
            {height}
            notch={NOTCH}
            {incognito}
          />{/await}
      </div>{/if}
    {#if canvas}<div class="canvas">
        {@render canvas(stage)}
      </div>{/if}
    {#if worded}<div class="day-words" style:opacity={near} inert={near < 0.5}>
        {#await loadDay() then { default: DeskDay }}<DeskDay
            {facts}
            {onfact}
            agent={offered}
          />{/await}
      </div>{/if}
  </div>

  <div class="drag" data-tauri-drag-region aria-hidden="true" style:height={`${TOP}px`}></div>

  {#if tools}<div
      class="tools"
      data-desk-foot
      data-desk-chrome
      data-focus-clear
      class:measured={primaryWidth > 0}
      style:height={`${FOOT.height}px`}
      style:inset-inline-start={primaryWidth ? `${toolsStart}px` : undefined}
      style:max-width={primaryWidth ? `${toolsMax}px` : undefined}
    >
      <div class="tools-row" bind:clientWidth={toolsWidth}>{@render tools(sizeTools)}</div>
    </div>{/if}

  <div
    class="field"
    data-desk-chrome
    data-desk-field
    data-focus-clear
    data-mode={mode}
    data-agent={offered ? "offered" : "refused"}
    data-away={away || undefined}
    inert={away}
    style:width={`${fieldWidth}px`}
    onkeydowncapture={keydown}
  >
    <div class="row" bind:clientHeight={barHeight}>{@render search(ask)}</div>
  </div>
</section>

<style>
  .desk {
    /* The field's list is a solid raised panel here: nothing on the desk
       shows through it. */
    --sky-card: transparent;
    --sky-card-edge: transparent;
    --sky-card-rim: transparent;

    position: relative;
    block-size: 100%;
    isolation: isolate;
  }

  /* The desk's layer: the window's material with its own, deeper wash. */
  .sheet {
    position: absolute;
    inset: 0;
    overflow: hidden;
    border-radius: var(--content-radius);
    background: var(--desk-sheet);
  }

  /* What is on the desk dissolves before it reaches the band the field
     stands in, so nothing is ever read cut by the window's top. */
  .canvas {
    position: absolute;
    inset: 0;
    mask-image: linear-gradient(to bottom, transparent 40px, black 88px);
  }

  /* The time and today's line stand over the empty canvas; the sky lies under it. */
  .rest {
    position: absolute;
    inset: 0;
    pointer-events: none;
  }

  .rest :global(:is(.day, .mark)) {
    z-index: 1;
  }

  .day-words {
    position: absolute;
    inset: 0;
    pointer-events: none;
  }

  .day-words > :global(*) {
    pointer-events: auto;
  }

  .drag {
    position: absolute;
    z-index: 1;
    inset-block-start: 0;
    inset-inline: 0;
  }

  /* The field is the window's, not the desk's: it stands in the notch with
     no surface of its own. */
  .field {
    position: absolute;
    z-index: 3;
    inset-block-start: 0;
    inset-inline: 0;
    display: flex;
    margin-inline: auto;
    transition:
      opacity var(--motion-fast) var(--ease-out),
      transform var(--motion-fast) var(--ease-out);
  }

  /* While the launcher's own line is open over the window, this field steps
     back: one field on screen at a time. */
  .field[data-away] {
    opacity: 0;
    transform: translateY(-4px);
  }

  @media (prefers-reduced-motion: reduce) {
    .field {
      transition: none;
    }

    .field[data-away] {
      transform: none;
    }
  }

  .row {
    position: relative;
    flex: 1;
    min-inline-size: 0;
    min-block-size: 52px;
  }

  /* The tools are the window's too: they stand in the notch rising from its foot. */
  .tools {
    position: absolute;
    z-index: 3;
    inset-block-end: 0;
    display: flex;
    inline-size: max-content;
  }

  .tools:not(.measured) {
    inset-inline: 0;
    margin-inline: auto;
  }

  .tools-row {
    display: flex;
    align-items: center;
    min-inline-size: 0;
    block-size: 100%;
  }

  @media (forced-colors: active) {
    .sheet {
      border: 1px solid CanvasText;
    }
  }
</style>
