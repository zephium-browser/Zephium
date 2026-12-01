<script lang="ts">
  import { EdgeLabel, type EdgeProps } from "@xyflow/svelte";
  import { elbow, roundedPath } from "$shared/canvas";
  import { tick } from "svelte";
  import IconButton from "$shared/ui/IconButton";
  import * as m from "$shared/i18n/messages";
  import type { SessionLinkState } from "$domain/sessions";
  import type { CanvasLink } from "../../lib/canvas-model";
  import { arrowAt, halfway, sideOf } from "../../lib/desk-agents";
  import { Cancel01Icon, RepeatIcon } from "../../lib/icons";

  let { sourceX, sourceY, targetX, targetY, data }: EdgeProps = $props();
  const cable = $derived(data?.cable as NonNullable<CanvasLink["cable"]>);
  const link = $derived(cable.link);
  const RAIL = 4;
  const route = $derived(elbow({ x: sourceX, y: sourceY }, { x: targetX, y: targetY }));
  const there = $derived(link.back ? sideOf(route, -RAIL) : route);
  const back = $derived(link.back ? sideOf(route, RAIL).toReversed() : null);
  const middle = $derived(halfway(route));
  const STATE: Record<SessionLinkState, () => string> = {
    idle: () => "",
    passing: m.desk_link_passing,
    reviewing: m.desk_link_reviewing,
    returning: m.desk_link_returning,
    passed: m.desk_link_passed,
    stopped: m.desk_link_stopped,
    needs_you: m.agent_needs_you,
  };
  const words = $derived(link.back && link.round > 0 ? m.desk_link_count(link) : "");
  const said = $derived(
    [
      m.desk_link_menu({ from: cable.from, to: cable.to }),
      link.back && link.round > 0 ? m.desk_link_round(link) : "",
      STATE[link.state](),
    ]
      .filter(Boolean)
      .join(". "),
  );
  const moving = $derived(link.state === "passing" || link.state === "returning");
  let group = $state<HTMLElement>();
</script>

<g
  class="cable"
  class:lit={cable.selected}
  data-state={link.state}
  data-cable={link.id}
  data-back={link.back ? "" : undefined}
>
  <path class="line" d={roundedPath(there)} />
  <path class="head" d={arrowAt(there)} />
  {#if back}
    <path class="line" d={roundedPath(back)} />
    <path class="head" d={arrowAt(back)} />
  {/if}
  {#if moving}
    <path
      class="band"
      d={roundedPath(link.state === "returning" && back ? back : there)}
      pathLength="1"
    />
  {/if}
  <path
    class="reach"
    d={roundedPath(route)}
    role="presentation"
    onpointerdown={(event) => {
      event.stopPropagation();
      cable.onselect();
    }}
  />
</g>
<EdgeLabel x={middle.x} y={middle.y} class="nodrag nopan cable-label" transparent>
  <div
    bind:this={group}
    class="cable-control"
    class:back={link.back}
    class:needs={link.state === "needs_you"}
    class:passed={link.state === "passed"}
    class:moving
    class:lit={cable.selected}
    role="group"
    aria-label={said}
    onpointerdown={() => cable.onselect()}
  >
    {#if cable.selected}<IconButton
        icon={RepeatIcon}
        label={m.desk_link_repeat()}
        size={13}
        buttonSize={22}
        shape="circle"
        active={link.back}
        aria-pressed={link.back}
        onclick={() => cable.onback(!link.back)}
      />{:else}<IconButton
        icon={RepeatIcon}
        label={said}
        size={12}
        buttonSize={22}
        shape="circle"
        onclick={() => {
          cable.onselect();
          void tick().then(() => group?.querySelector("button")?.focus());
        }}
      />{/if}
    {#if words}<span class="words">{words}</span>{/if}
    {#if cable.selected}<IconButton
        icon={Cancel01Icon}
        label={m.desk_link_remove()}
        size={12}
        buttonSize={22}
        shape="circle"
        onclick={() => cable.onremove()}
      />{/if}
  </div>
</EdgeLabel>

<style>
  .cable {
    color: var(--color-text);
  }

  .line,
  .head {
    fill: none;
    stroke: currentcolor;
    stroke-width: 1.25;
    stroke-linecap: round;
    stroke-linejoin: round;
    opacity: calc(var(--home-line-strength) * 2);
    transition: opacity var(--motion-fast) var(--ease-out);
  }

  .lit .line,
  .lit .head {
    stroke-width: 1.5;
    opacity: 0.6;
  }

  [data-state="stopped"] .line {
    stroke-dasharray: 2 5;
  }

  .reach {
    fill: none;
    stroke: transparent;
    stroke-width: 18;
    pointer-events: stroke;
    cursor: pointer;
  }

  .band {
    fill: none;
    stroke: var(--shimmer-lit, var(--color-text));
    stroke-width: 1.5;
    stroke-linecap: round;
    stroke-dasharray: 0.3 1.7;
    stroke-dashoffset: 0.3;
    opacity: 0.85;
    animation: band 2.4s linear infinite;
  }

  @keyframes band {
    0% {
      stroke-dashoffset: 0.3;
    }

    50%,
    100% {
      stroke-dashoffset: -1;
    }
  }

  :global(.cable-label) {
    z-index: 1;
  }

  .cable-control {
    display: inline-flex;
    align-items: center;
    gap: 2px;
    block-size: 24px;
    box-sizing: border-box;
    padding: 1px;
    border-radius: var(--radius-capsule);
    background: var(--home-object);
    box-shadow: var(--shadow-raised);
    color: var(--color-faint);
    font-size: var(--text-caption);
    line-height: 16px;
    white-space: nowrap;
    transition: color var(--motion-fast) var(--ease-out);
  }

  .words {
    font-variant-numeric: tabular-nums;
  }

  .cable-control:hover,
  .cable-control.lit,
  .cable-control.moving {
    color: var(--color-text);
  }

  .cable-control.back {
    color: var(--color-label-secondary);
  }

  .cable-control.needs {
    background: var(--color-accent-soft);
    color: var(--color-accent);
  }

  .cable-control.passed {
    color: var(--color-success);
  }

  .cable-control:has(.words):not(.lit) {
    padding-inline-end: 9px;
  }

  @media (prefers-reduced-motion: reduce) {
    .band {
      animation: none;
      stroke-dasharray: none;
    }
  }

  :global(:root[data-reduce-motion="true"]) .band {
    animation: none;
    stroke-dasharray: none;
  }
</style>
