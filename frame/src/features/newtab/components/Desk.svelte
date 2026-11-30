<script lang="ts">
  import { untrack, type Snippet } from "svelte";
  import { Tween } from "svelte/motion";
  import { quartOut } from "svelte/easing";
  import type { Rect, Viewport } from "$shared/canvas";
  import * as m from "$shared/i18n/messages";
  import { IS_MAC } from "$shared/platform";
  import { reducedMotion } from "$shared/lib/motion";
  import SegmentedControl from "$shared/ui/SegmentedControl";
  import { desks } from "$domain/desks";
  const loadDay = () => import("./DeskDay.svelte");
  import DeskGround from "./DeskGround.svelte";
  import { fieldWidth as fieldWidthFor, type FieldAsk, type FieldMode } from "../lib/field";
  import type { DeskStage } from "../lib/desk";
  import type { DayFact, DayFacts } from "../lib/day";
  import { deskRow } from "../lib/layout";
  import { groundPath, tabShape, type Notch } from "../lib/ground";

  let {
    search,
    canvas,
    docked = false,
    fresh = false,
    agentRefusal = m.desk_agent_not_yet(),
    incognito = false,
    facts = null,
    onfact,
    picture,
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
    /** The desk holds earlier days only: the day's words stand over their trail. */
    fresh?: boolean;
    /** Why the agent cannot take a request on this desk; null once it can. */
    agentRefusal?: string | null;
    /** A private window keeps nothing, and counts nothing. */
    incognito?: boolean;
    /** What the system can truly say about the day; the day's line is silent without it. */
    facts?: Readonly<DayFacts> | null;
    onfact?: (fact: DayFact) => void;
    /** Another desk's most recent page picture, where one is kept. */
    picture?: (desk: string) => string | null;
  } = $props();

  /** The notch the field stands in: the window's own material reaching down into the desk. */
  const NOTCH: Notch = { width: 560, height: 52, radius: 20, flare: 16 };
  /** The dock hanging from the notch: the switch at rest, the strip while the field is in use. */
  const DOCK = { width: 168, height: 30, open: 40, fillet: 10 };
  /** The band at the top that moves the window. */
  const TOP = NOTCH.height;
  /** The notch the desk's tools stand in, rising from the window's foot. */
  const FOOT = { height: 52, radius: 20, flare: 16, inset: 4, actions: 184 };

  let width = $state(0);
  let height = $state(0);
  let fieldWidth = $derived(fieldWidthFor(width));
  /** The field's own height: the notch grows down with its lines. */
  let barHeight = $state(NOTCH.height);
  let open = $state(false);
  const offered = $derived(agentRefusal === null);
  const inset = NOTCH.radius + DOCK.fillet;
  const dock = new Tween({ width: DOCK.width, height: DOCK.height }, { easing: quartOut });
  let opened = false;
  $effect(() => {
    const on = open;
    const next = on
      ? { width: Math.max(DOCK.width, fieldWidth - 2 * inset), height: DOCK.open }
      : { width: DOCK.width, height: DOCK.height };
    untrack(() => {
      // Only opening and folding move; a resize lands at once.
      void dock.set(next, { duration: on === opened || reducedMotion() ? 0 : 240 });
      opened = on;
    });
  });
  let notch = $derived<Notch>({
    ...NOTCH,
    width: fieldWidth,
    height: Math.max(NOTCH.height, Math.ceil(barHeight)),
    tab: {
      width: dock.current.width,
      height: dock.current.height,
      radius: Math.min(16, dock.current.height * 0.4),
      fillet: DOCK.fillet,
    },
  });
  let tint = $derived(tabShape(width, height, notch));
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
  // The frame the grain's pools stand in: the desk's own middle.
  const focus = { x: 0.5, y: 0.5, rx: 0.5, ry: 0.5 };
  // The dots are the desk's: they follow the camera the canvas reports, and
  // only a change is taken, so a still desk draws nothing.
  let view = $state.raw<Viewport | null>(null);
  let work = $state.raw<Rect | null>(null);
  const stage: DeskStage = {
    top: TOP + 20,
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
  let camera = $derived(docked && work ? view : null);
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
  // The desks an empty desk offers to continue, as the day's words count them.
  let continuing = $derived(
    worded && desks.ready && (!desks.current || desks.current.empty)
      ? desks.all.filter((one) => !one.front && !one.empty && !one.archived).length
      : 0,
  );
  let row = $derived(deskRow(width, height, continuing));
  // The dots open round the field and, on an empty desk, round its stacks.
  let clear = $derived([
    {
      x: (width - fieldWidth) / 2,
      y: 0,
      width: fieldWidth,
      height: notch.height + dock.current.height,
    },
    ...(near > 0.5 && row.count > 0
      ? [{ x: row.box.x - 16, y: row.box.y - 16, width: row.box.w + 32, height: row.box.h + 32 }]
      : []),
  ]);

  let mode = $state<FieldMode>("search");
  let dayWords = $state<HTMLElement>();
  /** The first desk to continue, where the keyboard goes down from the field. */
  const firstStack = () =>
    near > 0.5 ? dayWords?.querySelector<HTMLElement>('[role="group"] button') : null;
  // The agent being taken away never leaves the switch on it.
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
    set: (next) => {
      if (next === "search" || agentRefusal === null) mode = next;
    },
    enter: () => {
      if (agentRefusal === null) mode = "agent";
    },
    open: (on) => (open = on),
    leave: () => {
      const stack = firstStack();
      stack?.focus();
      return !!stack;
    },
  };
  let field = $state<HTMLElement>();
  const pick = (next: string) => ask.set(next === "agent" ? "agent" : "search");
  /** A press on the switch leaves the keyboard in the field; the arrow keys keep it on the switch. */
  const typeHere = () => field?.querySelector<HTMLElement>("textarea, input")?.focus();
  /** ⌘/ (Ctrl+/ off macOS) in the field turns the switch, while there is something to turn to. */
  function keydown(event: KeyboardEvent) {
    if (
      agentRefusal !== null ||
      event.key !== "/" ||
      event.shiftKey ||
      event.altKey ||
      !(IS_MAC ? event.metaKey && !event.ctrlKey : event.ctrlKey && !event.metaKey) ||
      event.isComposing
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
    {#if worded}<!-- ↑ from the stacks goes back up to the field. -->
      <!-- svelte-ignore a11y_no_static_element_interactions -->
      <div
        bind:this={dayWords}
        class="day-words"
        style:opacity={near}
        inert={near < 0.5}
        onkeydown={(event) => {
          if (event.key !== "ArrowUp" || !(event.target as Element).closest('[role="group"]'))
            return;
          event.preventDefault();
          typeHere();
        }}
      >
        {#await loadDay() then { default: DeskDay }}<DeskDay {facts} {onfact} {picture} />{/await}
      </div>{/if}
  </div>

  <div class="drag" data-tauri-drag-region aria-hidden="true" style:height={`${TOP}px`}></div>

  {#if tint}<div class="tab" aria-hidden="true" style:clip-path={`path("${tint}")`}></div>{/if}

  {#if tools}<div
      class="tools"
      data-desk-foot
      class:measured={primaryWidth > 0}
      style:height={`${FOOT.height}px`}
      style:inset-inline-start={primaryWidth ? `${toolsStart}px` : undefined}
      style:max-width={primaryWidth ? `${toolsMax}px` : undefined}
    >
      <div class="tools-row" bind:clientWidth={toolsWidth}>{@render tools(sizeTools)}</div>
    </div>{/if}

  <div
    bind:this={field}
    class="field"
    data-mode={mode}
    data-open={open}
    data-away={away || undefined}
    inert={away}
    style:width={`${fieldWidth}px`}
    style:--dock-inset={`${inset}px`}
    style:--dock-switch={`${DOCK.width}px`}
    style:--dock-height={`${dock.current.height}px`}
    onkeydowncapture={keydown}
  >
    <div class="row" bind:clientHeight={barHeight}>{@render search(ask)}</div>
    <!-- Where no agent can take a request, its side stays, quiet, and says why. -->
    <div
      class="switch"
      role="none"
      data-field-dock
      data-agent={offered ? "offered" : "refused"}
      title={agentRefusal ?? undefined}
      style:inset-block-start={`${notch.height}px`}
      style:block-size={`${dock.current.height}px`}
      onpointerdown={(event) => event.preventDefault()}
      onpointerup={typeHere}
    >
      <SegmentedControl
        label={m.desk_field_mode()}
        options={[
          { value: "search", label: m.desk_field_search() },
          { value: "agent", label: m.desk_field_agent(), disabled: !offered },
        ]}
        value={mode}
        size="compact"
        full
        onchange={pick}
      />
    </div>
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

  /* The dock is the notch's tab: one step of the desk's wash over the
     window's material, so field and dock read as one shape. */
  .tab {
    position: absolute;
    z-index: 2;
    inset: 0;
    background: var(--desk-dock);
    pointer-events: none;
  }

  .switch {
    position: absolute;
    inset-inline: 0;
    display: flex;
    align-items: center;
    justify-content: center;
  }

  /* Two words on the tab itself, and one plate that travels between them. */
  .switch :global(.segmented) {
    --seg-height: 24px;
    --seg-pad: 2px;
    --seg-radius: 9px;

    inline-size: calc(var(--dock-switch) - 12px);
    background: transparent;
  }

  .switch :global(.segment) {
    padding-inline: 8px;
    color: var(--color-faint);
    font-size: var(--text-label);
    letter-spacing: 0;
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

  .switch[data-agent="refused"] :global(.segment:disabled) {
    opacity: 0.4;
  }

  :global(:root[data-reduce-motion="true"]) .switch :global(.thumb) {
    transition: none;
  }

  @media (forced-colors: active) {
    .sheet {
      border: 1px solid CanvasText;
    }
  }
</style>
