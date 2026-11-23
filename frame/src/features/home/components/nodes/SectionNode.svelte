<script lang="ts">
  import { getContext } from "svelte";
  import {
    ArrowRight01Icon,
    ArrowUpRight01Icon,
    ViewOffSlashIcon,
  } from "@hugeicons/core-free-icons";
  import { canvasFar } from "$shared/canvas";
  import Icon from "$shared/ui/Icon";
  import { Shimmer } from "$shared/ui/presence";
  import * as m from "$shared/i18n/messages";
  import { homeTop, type HomeTop } from "../../lib/context";
  import type { HomeNode } from "../../lib/layout";
  import { nodeStop } from "../../lib/node";
  import { sectionRefusal } from "../../lib/refusal";

  let { id, data }: { id: string; data: { item: Extract<HomeNode, { kind: "section" }> } } =
    $props();
  const top = getContext<HomeTop>(homeTop);
  const stop = nodeStop();
  const far = getContext<{ far: boolean } | undefined>(canvasFar);
  let item = $derived(data.item);
  let row = $derived(item.row);
  let reading = $derived(item.inside?.state === "opening");
  let refused = $derived(item.inside?.state === "refused" ? item.inside.reason : null);
  let folds = $derived(!item.action && (row.menu || row.opens));
  // The pointer's way to show what a section holds; the keyboard's is → and ←.
  const toggle = (element: HTMLElement) => {
    const click = (event: MouseEvent) => {
      event.stopPropagation();
      top.fold(id);
    };
    const keep = (event: MouseEvent) => event.stopPropagation();
    element.addEventListener("click", click);
    element.addEventListener("dblclick", keep);
    return () => {
      element.removeEventListener("click", click);
      element.removeEventListener("dblclick", keep);
    };
  };
</script>

<div
  class="section"
  class:arrive={top.arrived(id)}
  class:action={item.action}
  class:open={item.open}
  class:selected={top.selected(id)}
  class:far={far?.far}
  role="button"
  tabindex="-1"
  aria-label={row.label}
  aria-pressed={top.selected(id)}
  aria-expanded={folds ? item.open : undefined}
  aria-busy={reading}
  aria-current={item.marked ? "true" : undefined}
  aria-describedby={refused ? `${id}-why` : undefined}
  style:inline-size={`${item.box.width}px`}
  style:block-size={`${item.box.height}px`}
  {@attach stop(id)}
>
  {#if !far?.far}
    <span class="label" dir="auto"
      >{#if reading}<Shimmer text={row.label} />{:else}{row.label}{/if}</span
    >
    {#if row.host && !item.action}<span class="away" aria-hidden="true"
        ><Icon icon={ArrowUpRight01Icon} size={11} /></span
      >{/if}
    {#if refused}
      <span class="quiet"><Icon icon={ViewOffSlashIcon} size={13} /></span>
      <span class="why" id={`${id}-why`}>{sectionRefusal(refused)}</span>
    {:else if item.action}
      <span class="glyph"><Icon icon={ArrowUpRight01Icon} size={12} /></span>
    {:else}
      {#if row.opened || item.marked}<span class="seen" aria-label={m.home_opened()}></span>{/if}
      {#if item.count}<span class="count">{item.count}</span>{/if}
      {#if folds}<span
          class="glyph turn"
          class:turned={item.open}
          aria-hidden="true"
          {@attach toggle}><Icon icon={ArrowRight01Icon} size={12} /></span
        >{/if}
    {/if}
  {/if}
</div>

<style>
  .section {
    box-sizing: border-box;
    display: flex;
    align-items: center;
    gap: 6px;
    padding: 0 10px 0 14px;
    border-radius: var(--home-row-radius);
    background: var(--home-object);
    box-shadow: var(--shadow-home-object);
    color: var(--color-text);
    font-size: var(--text-body);
    line-height: 16px;
    cursor: default;
  }

  .label {
    flex: 0 1 auto;
    min-inline-size: 0;
    overflow: hidden;
    font-weight: 550;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  /* On another host: said in full on hover. */
  .away {
    display: grid;
    flex: none;
    place-items: center;
    color: var(--color-faint);
  }

  .count {
    color: var(--color-faint);
    font-size: var(--text-caption);
    font-variant-numeric: tabular-nums;
  }

  .seen {
    flex: none;
    inline-size: 5px;
    block-size: 5px;
    border-radius: var(--radius-capsule);
    background: var(--color-muted);
  }

  .glyph,
  .quiet {
    display: grid;
    flex: none;
    place-items: center;
    color: var(--color-faint);
  }

  .turn {
    inline-size: 22px;
    block-size: 22px;
    margin-inline-end: -5px;
    border-radius: var(--radius-capsule);
    transition: rotate var(--motion-fast) var(--ease-out);
  }

  .turn:hover {
    background: var(--color-fill);
    color: var(--color-text);
  }

  .turned {
    rotate: 90deg;
  }

  .open {
    background: var(--home-object-open);
  }

  /* Seen from far a section has no picture or icon to show: it steps back for those that do. */
  .far {
    background: var(--home-object-soft);
    box-shadow: none;
  }

  .far.action {
    background: transparent;
  }

  /* What a site offers to do rather than show: words on the ground, no sheet. */
  .action {
    padding-inline-start: 12px;
    background: transparent;
    box-shadow: none;
    color: var(--color-muted);
  }

  .action .label {
    font-weight: 500;
  }

  .action.selected {
    background: var(--home-object);
  }

  .why {
    position: absolute;
    inline-size: 1px;
    block-size: 1px;
    overflow: hidden;
    clip-path: inset(50%);
    white-space: nowrap;
  }

  @media (prefers-reduced-motion: reduce) {
    .turn {
      transition: none;
    }
  }

  :global(:root[data-reduce-motion="true"]) .turn {
    transition: none;
  }

  .label + .glyph,
  .label + .seen,
  .label + .count,
  .label + .quiet {
    margin-inline-start: auto;
  }
</style>
