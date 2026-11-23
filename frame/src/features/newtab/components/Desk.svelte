<script lang="ts">
  import { untrack, type Snippet } from "svelte";
  import type { Rect, Viewport } from "$shared/canvas";
  import { fade } from "svelte/transition";
  import * as m from "$shared/i18n/messages";
  import { reducedMotion } from "$shared/lib/motion";
  import DeskGround from "./DeskGround.svelte";
  import FieldSwitch from "./FieldSwitch.svelte";
  import type { FieldMode } from "../lib/field";
  import type { DeskCamera, DeskStage } from "../lib/desk";

  let {
    search,
    canvas,
    kept,
    docked = false,
    agentRefusal = m.desk_agent_not_yet(),
  }: {
    /** The one field. */
    search: Snippet;
    /** What is on the desk, inset from the field's band at the foot. */
    canvas?: Snippet<[DeskStage]>;
    /** The person's kept apps, shown only while the desk is empty. */
    kept?: Snippet;
    /** The desk has something on it: the field docks at the foot. */
    docked?: boolean;
    /** Why the agent cannot take a request on this desk; null once it can. */
    agentRefusal?: string | null;
  } = $props();

  /** The field's widest; narrower windows keep a margin either side. */
  const FIELD_WIDTH = 680;
  const FIELD_ROW = 52;
  const SWITCH_ROW = 34;
  const PLATE = FIELD_ROW + SWITCH_ROW;
  /** The band at the top that moves the window. */
  const TOP = 40;
  /** The refusal stays this long once it has been said. */
  const REFUSAL_MS = 4000;

  let width = $state(0);
  let height = $state(0);
  let fieldWidth = $derived(Math.max(0, Math.min(FIELD_WIDTH, width - 48)));
  // On an empty desk the field stands a little above the middle, where the eye rests.
  let centredTop = $derived(Math.max(TOP + 16, Math.round(height * 0.4 - PLATE / 2)));
  let lift = $derived(docked ? 0 : Math.max(0, height - PLATE - centredTop));
  let focus = $derived(
    docked
      ? { x: 0.5, y: 0.44, rx: 0.56, ry: 0.6 }
      : {
          x: 0.5,
          y: height > 0 ? (centredTop + PLATE / 2) / height : 0.4,
          rx: 0.34,
          ry: 0.44,
        },
  );

  // The ground opens round the field wherever it stands.
  let clear = $derived({
    x: (width - fieldWidth) / 2,
    y: docked ? height - PLATE : centredTop,
    width: fieldWidth,
    height: PLATE,
  });

  // The dots are the desk's: they follow the camera the canvas reports, and
  // only a change is taken, so a still desk draws nothing.
  let view = $state.raw<Viewport | null>(null);
  let work = $state.raw<Rect | null>(null);
  const same = <T extends object>(a: T | null, b: T | null) =>
    a === b || (!!a && !!b && (Object.keys(a) as (keyof T)[]).every((key) => a[key] === b[key]));
  const stage: DeskStage = {
    top: TOP,
    foot: PLATE + 24,
    onviewport(next) {
      if (!same(view, next)) view = { x: next.x, y: next.y, zoom: next.zoom };
    },
    onwork(next) {
      if (!same(work, next)) work = next && { ...next };
    },
  };
  let camera = $derived<DeskCamera | null>(docked && view && work ? { view, work } : null);

  // The field only travels once it has been placed: a desk opening docked or
  // centred shows it there from the first frame.
  let placed = $state(false);
  $effect(() => {
    if (placed || width <= 0) return;
    const frame = requestAnimationFrame(() => (placed = true));
    return () => cancelAnimationFrame(frame);
  });

  let mode = $state<FieldMode>("search");
  let refused = $state(false);
  let refusedTimer: ReturnType<typeof setTimeout> | undefined;
  function refuse() {
    refused = true;
    clearTimeout(refusedTimer);
    refusedTimer = setTimeout(() => (refused = false), REFUSAL_MS);
  }
  $effect(() => () => clearTimeout(refusedTimer));
  // The agent being taken away never leaves the switch on it.
  $effect(() => {
    if (agentRefusal !== null) untrack(() => (mode = "search"));
  });
  function toggle() {
    if (mode === "search" && agentRefusal !== null) refuse();
    else mode = mode === "search" ? "agent" : "search";
  }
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
      !(event.target instanceof HTMLInputElement)
    )
      return;
    event.preventDefault();
    toggle();
  }
</script>

<!--
  The desk is the window's base: its own material, lit faintly where the work
  is, with a grain of dots that gathers there and dissolves toward the edges.
  The field stands in the middle of an empty desk and settles into the foot of
  the window once there is something on it, in one movement.
-->
<section
  class="desk"
  aria-label={m.desk_name()}
  data-docked={docked}
  bind:clientWidth={width}
  bind:clientHeight={height}
>
  <DeskGround {focus} {clear} {camera} />

  {#if canvas}<div class="canvas">
      {@render canvas(stage)}
    </div>{/if}

  <div class="drag" data-tauri-drag-region aria-hidden="true" style:height={`${TOP}px`}></div>

  {#if !docked && kept}<div
      class="kept"
      style:top={`${centredTop + PLATE + 28}px`}
      out:fade={{ duration: reducedMotion() ? 0 : 140 }}
    >
      {@render kept()}
    </div>{/if}

  <div
    class="field"
    data-docked={docked}
    data-placed={placed}
    data-mode={mode}
    style:width={`${fieldWidth}px`}
    style:height={`${PLATE}px`}
    style:translate={`0 ${-lift}px`}
    onkeydowncapture={keydown}
  >
    <div class="plate">
      <div class="row" style:height={`${FIELD_ROW}px`}>{@render search()}</div>
      <div class="band">
        <FieldSwitch {mode} {agentRefusal} onchange={(next) => (mode = next)} onrefused={refuse} />
        <p class="why" role="status">
          {#if refused && agentRefusal !== null}<span transition:fade={{ duration: 120 }}
              >{agentRefusal}</span
            >{/if}
        </p>
      </div>
    </div>
  </div>
</section>

<style>
  .desk {
    position: relative;
    block-size: 100%;
    overflow: hidden;
    isolation: isolate;
  }

  .canvas {
    position: absolute;
    inset: 0;
  }

  .drag {
    position: absolute;
    z-index: 1;
    inset-block-start: 0;
    inset-inline: 0;
  }

  .kept {
    position: absolute;
    z-index: 2;
    inset-inline: 24px;
    display: flex;
    justify-content: center;
    animation: kept-in var(--motion-page) var(--ease-emphasized) 60ms backwards;
  }

  @keyframes kept-in {
    from {
      opacity: 0;
      translate: 0 6px;
    }
  }

  /* Anchored at the foot and lifted to the middle while the desk is empty, so
     docking is one transform. */
  .field {
    position: absolute;
    z-index: 3;
    inset-block-end: 0;
    inset-inline: 0;
    margin-inline: auto;
  }

  .field[data-placed="true"] {
    transition: translate var(--motion-page) var(--ease-emphasized);
  }

  /* The control plane: the window's material lifted a breath, never edged.
     Free-standing it is rounded all round; docked, its foot becomes the
     window's own edge and turns out into it on two small fillets. */
  .plate {
    --plate-radius: var(--radius-panel);
    --fillet: 14px;

    position: relative;
    block-size: 100%;
    border-radius: var(--plate-radius);
    background-color: var(--control-plane);
    background-image: linear-gradient(var(--control-plane-top), transparent 60%);
    box-shadow: var(--shadow-control-plane);
    transition:
      border-radius var(--motion-page) var(--ease-emphasized),
      box-shadow var(--motion-page) var(--ease-emphasized),
      background-color var(--motion-fast) var(--ease-out);
  }

  .plate:focus-within {
    background-color: var(--control-plane-focus);
  }

  .field[data-docked="true"] .plate {
    border-end-start-radius: 0;
    border-end-end-radius: 0;
    box-shadow: var(--shadow-sheet);
  }

  .plate::before,
  .plate::after {
    content: "";
    position: absolute;
    inset-block-end: 0;
    inline-size: var(--fillet);
    block-size: var(--fillet);
    background-color: inherit;
    opacity: 0;
    pointer-events: none;
    transition: opacity var(--motion-base) var(--ease-out);
  }

  /* Physical sides: each fillet's curve is drawn for the side it stands on. */
  .plate::before {
    right: 100%;
    mask-image: radial-gradient(
      circle at 0 0,
      transparent calc(var(--fillet) - 0.5px),
      black var(--fillet)
    );
  }

  .plate::after {
    left: 100%;
    mask-image: radial-gradient(
      circle at 100% 0,
      transparent calc(var(--fillet) - 0.5px),
      black var(--fillet)
    );
  }

  .field[data-docked="true"] .plate::before,
  .field[data-docked="true"] .plate::after {
    opacity: 1;
    transition-delay: calc(var(--motion-page) * 0.5);
  }

  .row {
    position: relative;
    z-index: 1;
  }

  .band {
    position: relative;
    display: flex;
    justify-content: center;
    block-size: 34px;
  }

  .why {
    position: absolute;
    inset-inline-end: 18px;
    inset-block-start: 4px;
    max-inline-size: calc(50% - 64px);
    margin: 0;
    overflow: hidden;
    color: var(--color-muted);
    font-size: var(--text-caption);
    line-height: 22px;
    white-space: nowrap;
    mask-image: var(--mask-fade-end);
  }

  .why:dir(rtl) {
    mask-image: var(--mask-fade-end-rtl);
  }

  @media (prefers-reduced-motion: reduce) {
    .field[data-placed="true"],
    .plate,
    .plate::before,
    .plate::after {
      transition: none;
    }

    .kept {
      animation: none;
    }
  }

  :global(:root[data-reduce-motion="true"]) :is(.field[data-placed="true"], .plate) {
    transition: none;
  }

  :global(:root[data-reduce-motion="true"]) :is(.plate::before, .plate::after) {
    transition: none;
  }

  :global(:root[data-reduce-motion="true"]) .kept {
    animation: none;
  }

  @media (forced-colors: active) {
    .plate {
      border: 1px solid CanvasText;
    }
  }
</style>
