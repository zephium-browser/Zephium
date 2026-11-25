<script lang="ts">
  import { untrack, type Snippet } from "svelte";
  import type { Rect, Viewport } from "$shared/canvas";
  import * as m from "$shared/i18n/messages";
  import DeskDay from "./DeskDay.svelte";
  import DeskGround from "./DeskGround.svelte";
  import type { FieldAsk, FieldMode } from "../lib/field";
  import type { DeskCamera, DeskStage } from "../lib/desk";
  import { groundPath, notchWidth, type Notch } from "../lib/ground";

  let {
    search,
    canvas,
    docked = false,
    fresh = false,
    agentRefusal = m.desk_agent_not_yet(),
    incognito = false,
    ontasks,
    ontime,
  }: {
    /** The one field, told whether it asks the agent. */
    search: Snippet<[FieldAsk]>;
    /** What is on the desk, inset from the field's band. */
    canvas?: Snippet<[DeskStage]>;
    /** The desk has something on it. */
    docked?: boolean;
    /** The desk holds earlier days only: the day's words stand over their trail. */
    fresh?: boolean;
    /** Why the agent cannot take a request on this desk; null once it can. */
    agentRefusal?: string | null;
    /** A private window keeps nothing, and counts nothing. */
    incognito?: boolean;
    ontasks?: () => void;
    ontime?: () => void;
  } = $props();

  /** The notch the field stands in: the window's own material reaching down into the desk. */
  const NOTCH: Notch = { width: 720, height: 52, radius: 20, flare: 16 };
  /** The band at the top that moves the window. */
  const TOP = NOTCH.height;
  /** The notch the desk's tools stand in, rising from the window's foot. */
  const FOOT = { height: 52, radius: 20, flare: 16, inset: 4, actions: 184 };

  let width = $state(0);
  let height = $state(0);
  let fieldWidth = $derived(notchWidth(width, NOTCH));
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
  let sheet = $derived(groundPath(width, height, NOTCH, [], foot));
  function sizeTools(primary: number, rightToLeft: boolean) {
    primaryWidth = primary;
    rtl = rightToLeft;
  }
  // The frame the grain's pools stand in: the desk's own middle.
  const focus = { x: 0.5, y: 0.5, rx: 0.5, ry: 0.5 };
  // The dots are the desk's: they follow the camera the canvas reports, and
  // only a change is taken, so a still desk draws nothing.
  let view = $state.raw<Viewport | null>(null);
  let work = $state.raw<Rect | null>(null);
  const same = <T extends object>(a: T | null, b: T | null) =>
    a === b || (!!a && !!b && (Object.keys(a) as (keyof T)[]).every((key) => a[key] === b[key]));
  const stage: DeskStage = {
    top: TOP + 20,
    enterAgent: () => ask.enter(),
    foot: 28,
    get rest() {
      return height > 0 ? Math.round(height * 0.34 + 156) : null;
    },
    onviewport(next) {
      if (!same(view, next)) view = { x: next.x, y: next.y, zoom: next.zoom };
    },
    onwork(next) {
      if (!same(work, next)) work = next && { ...next };
    },
    tools(next) {
      tools = next;
      if (!next) primaryWidth = 0;
    },
  };
  let camera = $derived<DeskCamera | null>(docked && view && work ? { view, work } : null);
  // The day's words stand on an empty desk, and over the trail of earlier
  // days until the person travels into it.
  let worded = $derived(!incognito && (!docked || fresh));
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
  // The dots open round the field and, on an empty desk, round the day's words.
  let clear = $derived([
    { x: (width - fieldWidth) / 2, y: 0, width: fieldWidth, height: NOTCH.height },
    ...(worded && near > 0.5
      ? [{ x: width / 2 - 240, y: height * 0.34 - 12, width: 480, height: 116 }]
      : []),
  ]);

  let mode = $state<FieldMode>("search");
  // The agent being taken away never leaves the switch on it.
  $effect(() => {
    if (agentRefusal !== null) untrack(() => (mode = "search"));
  });
  // Fetched only once the agent is offered, so a desk without it never pays for it.
  const loadToggle = () => import("./AgentToggle.svelte");
  const ask: FieldAsk = {
    get agent() {
      return mode === "agent";
    },
    back: () => (mode = "search"),
    enter: () => {
      if (agentRefusal === null) mode = "agent";
    },
  };
  /*
   * Tab in the field changes what the request is, and only while there is
   * something to change to: with the agent unavailable Tab moves on as
   * anywhere else. Shift+Tab always leaves backward, and F6 moves to the next
   * part of the window, so the field never holds the keyboard.
   */
  function keydown(event: KeyboardEvent) {
    if (
      agentRefusal !== null ||
      event.key !== "Tab" ||
      event.shiftKey ||
      event.altKey ||
      event.ctrlKey ||
      event.metaKey ||
      event.isComposing ||
      !(event.target instanceof HTMLInputElement || event.target instanceof HTMLTextAreaElement)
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
    <DeskGround {focus} {clear} {camera} />
    {#if canvas}<div class="canvas">
        {@render canvas(stage)}
      </div>{/if}
    {#if worded}<div class="day-words" style:opacity={near} inert={near < 0.5}>
        <DeskDay {ontasks} {ontime} />
      </div>{/if}
  </div>

  <div class="drag" data-tauri-drag-region aria-hidden="true" style:height={`${TOP}px`}></div>

  {#if tools}<div
      class="tools"
      class:measured={primaryWidth > 0}
      style:height={`${FOOT.height}px`}
      style:inset-inline-start={primaryWidth ? `${toolsStart}px` : undefined}
      style:max-width={primaryWidth ? `${toolsMax}px` : undefined}
    >
      <div class="tools-row" bind:clientWidth={toolsWidth}>{@render tools(sizeTools)}</div>
    </div>{/if}

  <div
    class="field"
    data-mode={mode}
    style:width={`${fieldWidth}px`}
    style:height={`${NOTCH.height}px`}
    onkeydowncapture={keydown}
  >
    <div class="row">{@render search(ask)}</div>
    <!-- The agent is offered only where it can take a request. -->
    {#if agentRefusal === null}<div class="mode">
        {#await loadToggle() then { default: AgentToggle }}<AgentToggle
            on={mode === "agent"}
            onchange={(on) => (mode = on ? "agent" : "search")}
          />{/await}
      </div>{/if}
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
    mask-image: linear-gradient(to bottom, transparent 30px, black 78px);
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
    align-items: center;
    margin-inline: auto;
  }

  .row {
    position: relative;
    flex: 1;
    min-inline-size: 0;
    block-size: 100%;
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

  .mode {
    flex: none;
    padding-inline-end: 10px;
  }

  @media (forced-colors: active) {
    .sheet {
      border: 1px solid CanvasText;
    }
  }
</style>
