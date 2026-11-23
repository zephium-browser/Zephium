<script lang="ts">
  import { onMount, untrack, type Snippet } from "svelte";
  import { Settings01Icon } from "@hugeicons/core-free-icons";
  import { accountFoot, accountSession } from "$domain/account";
  import IconButton from "$shared/ui/IconButton";
  import type { Rect, Viewport } from "$shared/canvas";
  import { fade } from "svelte/transition";
  import * as m from "$shared/i18n/messages";
  import DeskDay from "./DeskDay.svelte";
  import DeskGround from "./DeskGround.svelte";
  import NewTabAccount from "./NewTabAccount.svelte";
  import FieldSwitch from "./FieldSwitch.svelte";
  import type { FieldMode } from "../lib/field";
  import type { DeskCamera, DeskStage } from "../lib/desk";
  import { groundPath, notchWidth, type Notch } from "../lib/ground";

  let {
    search,
    canvas,
    docked = false,
    agentRefusal = m.desk_agent_not_yet(),
    incognito = false,
    oncustomize,
    onaccount,
    ontasks,
    ontime,
  }: {
    /** The one field. */
    search: Snippet;
    /** What is on the desk, inset from the field's band at the foot. */
    canvas?: Snippet<[DeskStage]>;
    /** The desk has something on it: the field docks at the foot. */
    docked?: boolean;
    /** Why the agent cannot take a request on this desk; null once it can. */
    agentRefusal?: string | null;
    /** A private window keeps nothing: no day, no account. */
    incognito?: boolean;
    oncustomize?: () => void;
    onaccount?: (intent: "account" | "credits") => void;
    ontasks?: () => void;
    ontime?: () => void;
  } = $props();

  const account = accountFoot({ private: () => incognito });
  onMount(() => {
    void accountSession.retain();
    return () => accountSession.release();
  });

  /** The notch the field stands in: the window's own material reaching down into the desk. */
  const NOTCH: Notch = { width: 720, height: 52, radius: 20, flare: 16 };
  /** The band at the top that moves the window. */
  const TOP = NOTCH.height;
  /** The refusal stays this long once it has been said. */
  const REFUSAL_MS = 4000;

  let width = $state(0);
  let height = $state(0);
  let fieldWidth = $derived(notchWidth(width, NOTCH));
  let sheet = $derived(groundPath(width, height, NOTCH));
  // With nothing on the desk the grain gathers in the middle; with work, round it.
  let focus = $derived({ x: 0.5, y: 0.46, rx: docked ? 0.6 : 0.42, ry: docked ? 0.62 : 0.5 });
  // The dots open round the field and, on an empty desk, round the day's words.
  let clear = $derived([
    { x: (width - fieldWidth) / 2, y: 0, width: fieldWidth, height: NOTCH.height },
    ...(docked || incognito
      ? []
      : [{ x: width / 2 - 250, y: height * 0.34 - 4, width: 500, height: 118 }]),
  ]);

  // The dots are the desk's: they follow the camera the canvas reports, and
  // only a change is taken, so a still desk draws nothing.
  let view = $state.raw<Viewport | null>(null);
  let work = $state.raw<Rect | null>(null);
  const same = <T extends object>(a: T | null, b: T | null) =>
    a === b || (!!a && !!b && (Object.keys(a) as (keyof T)[]).every((key) => a[key] === b[key]));
  const stage: DeskStage = {
    top: TOP + 20,
    foot: 28,
    onviewport(next) {
      if (!same(view, next)) view = { x: next.x, y: next.y, zoom: next.zoom };
    },
    onwork(next) {
      if (!same(work, next)) work = next && { ...next };
    },
  };
  let camera = $derived<DeskCamera | null>(docked && view && work ? { view, work } : null);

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
    {#if !incognito}<DeskDay open={!docked} {ontasks} {ontime} />{/if}
  </div>

  <!-- The person's account and the window's settings: the desk's own corner. -->
  <div class="corner" style:block-size={`${TOP}px`}>
    {#if onaccount && account.available}<NewTabAccount {account} {onaccount} />{/if}
    {#if oncustomize}<IconButton
        icon={Settings01Icon}
        label={m.settings_title()}
        shape="circle"
        size={16}
        buttonSize={30}
        onclick={oncustomize}
      />{/if}
  </div>

  <div class="drag" data-tauri-drag-region aria-hidden="true" style:height={`${TOP}px`}></div>

  <div
    class="field"
    data-mode={mode}
    style:width={`${fieldWidth}px`}
    style:height={`${NOTCH.height}px`}
    onkeydowncapture={keydown}
  >
    <div class="row">{@render search()}</div>
    <!-- The choice is offered once there are two things to choose between. -->
    {#if agentRefusal === null}<div class="mode">
        <FieldSwitch {mode} {agentRefusal} onchange={(next) => (mode = next)} onrefused={refuse} />
      </div>{/if}
    <p class="why" role="status">
      {#if refused && agentRefusal !== null}<span transition:fade={{ duration: 120 }}
          >{agentRefusal}</span
        >{/if}
    </p>
  </div>
</section>

<style>
  .desk {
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

  .corner {
    position: absolute;
    z-index: 3;
    inset-block-start: 0;
    inset-inline-end: 12px;
    display: flex;
    align-items: center;
    gap: 6px;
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

  .mode {
    flex: none;
    padding-inline-end: 10px;
  }

  .why {
    position: absolute;
    inset-block-start: calc(100% + 10px);
    inset-inline: 0;
    margin: 0;
    color: var(--color-muted);
    font-size: var(--text-caption);
    text-align: center;
    pointer-events: none;
  }

  @media (forced-colors: active) {
    .sheet {
      border: 1px solid CanvasText;
    }
  }
</style>
