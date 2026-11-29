<script lang="ts">
  import * as m from "$shared/i18n/messages";
  import { ArrowDown01Icon } from "@hugeicons/core-free-icons";
  import Icon from "$shared/ui/Icon";

  let {
    desk,
    name,
    count,
    collapsed,
    controls,
    ontoggle,
  }: {
    desk: string;
    name: string;
    count: number;
    collapsed: boolean;
    /** The group's list, which this head folds. */
    controls: string;
    ontoggle: () => void;
  } = $props();
</script>

<!-- A desk's name over its pages: it folds them, and a page dropped on it
     moves to that desk. -->
<div class="group-head" data-desk-drop={desk}>
  <button
    type="button"
    aria-expanded={!collapsed}
    aria-controls={controls}
    aria-label={count === 1 ? m.left_desk_fold_one({ name }) : m.left_desk_fold({ name, count })}
    onclick={ontoggle}
  >
    <span class="name" dir="auto">{name}</span>
    {#if collapsed}<span class="count">{count}</span>{/if}
    <span class="chevron" data-collapsed={collapsed || undefined}
      ><Icon icon={ArrowDown01Icon} size={12} strokeWidth={2} /></span
    >
  </button>
</div>

<style>
  .group-head {
    display: flex;
    padding-inline: var(--sidebar-inset);
    padding-block-start: 6px;
  }

  button {
    display: flex;
    flex: 1;
    align-items: center;
    gap: 6px;
    min-inline-size: 0;
    block-size: 24px;
    padding-inline: 9px 6px;
    border: 0;
    border-radius: var(--radius-control-compact);
    background: transparent;
    color: var(--color-faint);
    font: inherit;
    font-size: var(--text-caption);
    font-weight: 600;
    text-align: start;
    cursor: default;
    transition:
      background-color var(--motion-fast) var(--ease-out),
      color var(--motion-fast) var(--ease-out);
  }

  button:hover {
    color: var(--color-muted);
  }

  button:focus-visible {
    outline-offset: -2px;
  }

  .name {
    min-inline-size: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .count {
    flex: none;
    font-variant-numeric: tabular-nums;
  }

  .chevron {
    display: grid;
    flex: none;
    margin-inline-start: auto;
    opacity: 0;
    place-items: center;
    transition:
      opacity var(--motion-fast) var(--ease-out),
      rotate var(--motion-fast) var(--ease-out);
  }

  button:is(:hover, :focus-visible) .chevron {
    opacity: 1;
  }

  .chevron[data-collapsed] {
    rotate: -90deg;
  }

  .chevron[data-collapsed]:dir(rtl) {
    rotate: 90deg;
  }

  @media (prefers-reduced-motion: reduce) {
    button,
    .chevron {
      transition: none;
    }
  }
</style>
