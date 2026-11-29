<script lang="ts">
  import { untrack, type Snippet } from "svelte";
  import type { Rect, Viewport } from "$shared/canvas";
  import * as m from "$shared/i18n/messages";
  import { IS_MAC } from "$shared/platform";
  import { duration, reducedMotion } from "$shared/lib/motion";
  import SegmentedControl from "$shared/ui/SegmentedControl";
  import { fade } from "svelte/transition";
  import DotGround from "$shared/ui/DotGround";
  import type { FieldAsk, FieldMode } from "../lib/field";
  import type { DeskCamera, DeskStage } from "../lib/desk";
  import { groundPath, notchWidth, tabShape, type Notch } from "../lib/ground";

  let {
    search,
    canvas,
    today,
    showingToday = true,
    agentRefusal = m.desk_agent_not_yet(),
  }: {
    /** The one field, told whether it asks the agent. */
    search: Snippet<[FieldAsk]>;
    /** What is on the desk, inset from the field's band. */
    canvas?: Snippet<[DeskStage]>;
    today?: Snippet<[number, () => void]>;
    showingToday?: boolean;
    agentRefusal?: string | null;
  } = $props();

  /** The notch the field stands in: the window's own material reaching down into the desk. */
  const NOTCH: Notch = { width: 600, height: 52, radius: 20, flare: 16 };
  /** The dock hanging from the notch: the switch at rest, the strip while the field is in use. */
  const DOCK = { width: 168, height: 30, open: 40, fillet: 10 };
  /** The band at the top that moves the window. */
  const TOP = NOTCH.height;
  let width = $state(0);
  let height = $state(0);
  let fieldWidth = $derived(notchWidth(width, NOTCH));
  /** The field's own height: the notch grows down with its lines. */
  let barHeight = $state(NOTCH.height);
  let open = $state(false);
  const offered = $derived(agentRefusal === null);
  const dockVisible = $derived(offered || open);
  const inset = NOTCH.radius + DOCK.fillet;
  const dockHeight = $derived(open ? DOCK.open : DOCK.height);
  const dockWidth = $derived(open ? Math.max(DOCK.width, fieldWidth - 2 * inset) : DOCK.width);
  const notchHeight = $derived(Math.max(NOTCH.height, Math.ceil(barHeight)));
  let notch = $derived<Notch>({
    ...NOTCH,
    height: notchHeight,
    tab: dockVisible
      ? {
          width: dockWidth,
          height: dockHeight,
          radius: Math.min(16, dockHeight * 0.4),
          fillet: DOCK.fillet,
        }
      : undefined,
  });
  let tint = $derived(tabShape(width, height, notch));
  let sheet = $derived(groundPath(width, height, notch));
  let canvasHost = $state<HTMLElement>();
  const updateInert = () => {
    const surface = canvasHost?.querySelector<HTMLElement>(".work-canvas, .home-canvas");
    if (surface) surface.inert = showingToday;
  };
  $effect(updateInert);
  // The frame the grain's pools stand in: the desk's own middle.
  const focus = { x: 0.5, y: 0.5, rx: 0.5, ry: 0.5 };
  // The dots are the desk's: they follow the camera the canvas reports, and
  // only a change is taken, so a still desk draws nothing.
  let view = $state.raw<Viewport | null>(null);
  let work = $state.raw<Rect | null>(null);
  const same = <T extends object>(a: T | null, b: T | null) =>
    a === b || (!!a && !!b && (Object.keys(a) as (keyof T)[]).every((key) => a[key] === b[key]));
  const stage: DeskStage = {
    get top() {
      return notchHeight + (dockVisible ? dockHeight : 0);
    },
    enterAgent: () => ask.enter(),
    foot: 72,
    get rest() {
      return height > 0 ? Math.round(height * 0.34 + 156) : null;
    },
    onviewport(next) {
      if (!same(view, next)) view = { x: next.x, y: next.y, zoom: next.zoom };
    },
    onwork(next) {
      if (!same(work, next)) work = next && { ...next };
      updateInert();
    },
  };
  let camera = $derived<DeskCamera | null>(!showingToday && view && work ? { view, work } : null);
  let clear = $derived([
    {
      x: (width - fieldWidth) / 2,
      y: 0,
      width: fieldWidth,
      height: stage.top,
    },
  ]);

  let mode = $state<FieldMode>("search");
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
  };
  let field = $state<HTMLElement>();
  const pick = (next: string) => ask.set(next === "agent" ? "agent" : "search");
  /** A press on the switch leaves the keyboard in the field; the arrow keys keep it on the switch. */
  const typeHere = () => field?.querySelector<HTMLElement>("textarea, input")?.focus();
  const agentTooltip = (node: HTMLElement) => {
    const agent = node.querySelectorAll("button")[1];
    agent?.setAttribute("title", m.desk_field_agent_hint({ keys: IS_MAC ? "⌘↩" : "Ctrl+Enter" }));
  };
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
  data-today={showingToday}
  data-menu-material="opaque"
  bind:clientWidth={width}
  bind:clientHeight={height}
>
  <div class="sheet" style:clip-path={sheet ? `path(evenodd, "${sheet}")` : undefined}>
    <DotGround {focus} {clear} view={camera?.view} />
  </div>

  <div class="drag" data-tauri-drag-region aria-hidden="true" style:height={`${TOP}px`}></div>

  {#if tint}<div class="tab" aria-hidden="true" style:clip-path={`path("${tint}")`}></div>{/if}

  <div
    bind:this={field}
    class="field"
    data-mode={mode}
    data-open={open}
    style:width={`${fieldWidth}px`}
    style:--dock-inset={`${inset}px`}
    style:--dock-switch={`${DOCK.width}px`}
    style:--dock-height={dockVisible ? `${dockHeight}px` : undefined}
    onkeydowncapture={keydown}
  >
    <div class="row" bind:clientHeight={barHeight}>{@render search(ask)}</div>
    <!-- The agent is offered only where it can take a request. -->
    {#if offered}<div
        class="switch"
        role="none"
        data-field-dock
        {@attach agentTooltip}
        style:inset-block-start={`${notch.height}px`}
        style:block-size={`${dockHeight}px`}
        onpointerdown={(event) => event.preventDefault()}
        onpointerup={typeHere}
      >
        <SegmentedControl
          label={m.desk_field_mode()}
          options={[
            { value: "search", label: m.desk_field_search() },
            { value: "agent", label: m.desk_field_agent() },
          ]}
          value={mode}
          size="compact"
          full
          onchange={pick}
        />
      </div>{/if}
  </div>
  {#if today && showingToday}<div
      class="today"
      tabindex="-1"
      transition:fade={{ duration: reducedMotion() ? 0 : duration("fast") }}
    >
      {@render today(stage.top, typeHere)}
    </div>{/if}
  {#if canvas}<div bind:this={canvasHost} class="canvas">
      {@render canvas(stage)}
    </div>{/if}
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
    background: var(--color-canvas);
  }

  .canvas,
  .today {
    position: absolute;
    inset: 0;
  }

  .today {
    z-index: 1;
    pointer-events: none;
  }

  .desk[data-today="true"] .canvas :global(.home-canvas),
  .desk[data-today="true"] .canvas :global(.work-canvas:not(.canvas-card[inert] *)) {
    visibility: hidden;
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

  :global(:root[data-reduce-motion="true"]) .switch :global(.thumb) {
    transition: none;
  }

  @media (forced-colors: active) {
    .sheet {
      border: 1px solid CanvasText;
    }
  }
</style>
