<script lang="ts">
  import { tick } from "svelte";
  import type { Tip, TooltipSide } from "./context";

  let { shown }: { shown: { node: HTMLElement; tip: Tip } | null } = $props();

  const GAP = 6;
  const EDGE = 8;
  const OPPOSITE: Record<TooltipSide, TooltipSide> = {
    top: "bottom",
    bottom: "top",
    left: "right",
    right: "left",
  };
  const uid = $props.id();

  let box: HTMLDivElement;
  let anchor: HTMLElement | null = null;
  let content = $state<Tip | null>(null);

  // One element for the window, in the top layer above menus and modal dialogs alike.
  $effect(() => {
    const next = shown;
    if (next) void show(next.node, next.tip);
    else hide();
  });

  async function show(node: HTMLElement, tip: Tip) {
    const open = box.matches(":popover-open") && box.dataset.state !== "closed";
    content = tip;
    box.dataset.state = open && anchor !== node ? "instant" : "open";
    if (!box.matches(":popover-open")) box.showPopover();
    anchor = node;
    await tick();
    if (anchor === node) place(node, tip.side);
  }

  function hide() {
    anchor = null;
    if (!box?.matches(":popover-open") || box.dataset.state === "closed") return;
    box.dataset.state = "closed";
    if (box.getAnimations().length === 0) box.hidePopover();
  }

  function settle() {
    if (box.dataset.state === "closed" && box.matches(":popover-open")) box.hidePopover();
  }

  function place(node: HTMLElement, wanted: TooltipSide) {
    const at = node.getBoundingClientRect();
    const own = box.getBoundingClientRect();
    const width = window.innerWidth;
    const height = window.innerHeight;
    const fits = (side: TooltipSide) =>
      side === "bottom"
        ? at.bottom + GAP + own.height <= height - EDGE
        : side === "top"
          ? at.top - GAP - own.height >= EDGE
          : side === "right"
            ? at.right + GAP + own.width <= width - EDGE
            : at.left - GAP - own.width >= EDGE;
    const side = !fits(wanted) && fits(OPPOSITE[wanted]) ? OPPOSITE[wanted] : wanted;
    const across = side === "top" || side === "bottom";
    const x = across
      ? at.left + at.width / 2 - own.width / 2
      : side === "right"
        ? at.right + GAP
        : at.left - GAP - own.width;
    const y = across
      ? side === "bottom"
        ? at.bottom + GAP
        : at.top - GAP - own.height
      : at.top + at.height / 2 - own.height / 2;
    const clamp = (value: number, size: number, room: number) =>
      Math.round(Math.min(Math.max(value, EDGE), Math.max(EDGE, room - EDGE - size)));
    box.style.translate = `${clamp(x, own.width, width)}px ${clamp(y, own.height, height)}px`;
    box.dataset.side = side;
  }
</script>

<div
  bind:this={box}
  id="{uid}-tooltip"
  class="ui-tooltip"
  role="tooltip"
  popover="manual"
  onanimationend={settle}
>
  {#if content}<span class="ui-tooltip-label">{content.label}</span>
    {#if content.keys.length}<span class="ui-tooltip-keys" aria-hidden="true"
        >{#each content.keys as key, index (index)}<kbd>{key}</kbd>{/each}</span
      >{/if}{/if}
</div>

<style>
  .ui-tooltip {
    position: fixed;
    inset: 0 auto auto 0;
    margin: 0;
    border: 0;
    overflow: visible;
    display: flex;
    align-items: center;
    gap: 8px;
    box-sizing: border-box;
    max-inline-size: 260px;
    min-block-size: 24px;
    padding: 4px 8px;
    border-radius: var(--radius-inset);
    background: var(--color-float);
    box-shadow: var(--shadow-float);
    color: var(--color-text);
    font-size: var(--text-label);
    font-weight: 500;
    line-height: 16px;
    pointer-events: none;
    animation: ui-tooltip-in var(--motion-ui-fast) var(--ease-ui);
  }

  .ui-tooltip-label {
    overflow-wrap: anywhere;
  }

  .ui-tooltip-keys {
    display: inline-flex;
    flex: none;
    gap: 2px;
    color: var(--color-faint);
  }

  kbd {
    font-family: inherit;
    font-size: inherit;
    font-variant-numeric: tabular-nums;
  }

  /* Moving between neighbours carries the tooltip over without a second entrance. */
  .ui-tooltip:global([data-state="instant"]) {
    animation: none;
  }

  .ui-tooltip:not(:popover-open) {
    display: none;
  }

  .ui-tooltip:global([data-state="closed"]) {
    animation: ui-tooltip-out var(--motion-instant) var(--ease-exit) forwards;
  }

  .ui-tooltip:global([data-side="bottom"]) {
    transform-origin: top center;
  }

  .ui-tooltip:global([data-side="top"]) {
    transform-origin: bottom center;
  }

  .ui-tooltip:global([data-side="right"]) {
    transform-origin: center left;
  }

  .ui-tooltip:global([data-side="left"]) {
    transform-origin: center right;
  }

  @keyframes ui-tooltip-in {
    from {
      opacity: 0;
      transform: scale(0.96);
    }
  }

  @keyframes ui-tooltip-out {
    to {
      opacity: 0;
    }
  }

  @media (prefers-reduced-motion: reduce) {
    .ui-tooltip {
      animation-name: ui-tooltip-fade;
    }
  }

  :global(:root[data-reduce-motion="true"]) .ui-tooltip {
    animation-name: ui-tooltip-fade;
  }

  @keyframes ui-tooltip-fade {
    from {
      opacity: 0;
    }
  }

  @media (forced-colors: active) {
    .ui-tooltip {
      border: 1px solid CanvasText;
    }
  }
</style>
