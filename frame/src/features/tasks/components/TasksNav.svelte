<script lang="ts">
  import Icon from "$shared/ui/Icon";
  import type { IconSvgElement } from "@hugeicons/svelte";
  import {
    Calendar03Icon,
    Delete02Icon,
    InboxIcon,
    Robot01Icon,
    Sun03Icon,
    Tick02Icon,
  } from "@hugeicons/core-free-icons";
  import * as m from "$shared/i18n/messages";
  import type { TasksModel } from "../lib/model.svelte";
  import { navItems, type NavItem } from "../lib/nav";
  import { samePlace } from "../lib/place";

  let { model, oninbox }: { model: TasksModel; oninbox: () => void } = $props();
  let items = $derived(navItems(model));
  const ICONS: Partial<Record<string, IconSvgElement>> = {
    today: Sun03Icon,
    upcoming: Calendar03Icon,
    agents: Robot01Icon,
    done: Tick02Icon,
    trash: Delete02Icon,
  };

  const current = (item: NavItem) =>
    !item.inbox && item.place !== null && !model.query && samePlace(item.place, model.place);
</script>

{#snippet entry(item: NavItem)}
  <li>
    <button
      type="button"
      class="item"
      data-depth={item.depth}
      aria-current={current(item) ? "page" : undefined}
      onclick={() => (item.inbox ? oninbox() : item.place && model.go(item.place))}
    >
      {#if item.inbox}<Icon
          icon={InboxIcon}
          size={15}
        />{:else if item.place && ICONS[item.place.kind]}<Icon
          icon={ICONS[item.place.kind]!}
          size={15}
        />{:else if item.depth === 0}<span class="dot" aria-hidden="true"></span>{/if}
      <span class="label">{item.label}</span>
      {#if item.count}<span class="count">{item.count}</span>{/if}
    </button>
  </li>
{/snippet}

<nav class="nav" aria-label={m.tasks_places()}>
  <ul>
    {#each items.top as item (item.label)}{@render entry(item)}{/each}
  </ul>
  {#if items.areas.length}<h3>{m.tasks_place_areas()}</h3>
    <ul>
      {#each items.areas as item, index (index)}{@render entry(item)}{/each}
    </ul>{:else}<p class="empty">{m.tasks_empty_areas()}</p>{/if}
  <ul class="bottom">
    {#each items.bottom as item (item.label)}{@render entry(item)}{/each}
  </ul>
</nav>

<style>
  .nav {
    display: flex;
    flex-direction: column;
    flex: none;
    inline-size: 208px;
    box-sizing: border-box;
    padding: 4px 8px 12px;
    overflow-y: auto;
  }

  ul {
    display: grid;
    gap: 1px;
    margin: 0;
    padding: 0;
    list-style: none;
  }

  .bottom {
    margin-block-start: auto;
    padding-block-start: 12px;
  }

  h3 {
    margin: 14px 0 4px;
    padding: 0 10px;
    color: var(--color-muted);
    font-size: var(--text-caption);
    font-weight: 550;
  }

  .item {
    display: flex;
    align-items: center;
    gap: 10px;
    inline-size: 100%;
    block-size: 30px;
    padding: 0 10px;
    border: 0;
    border-radius: var(--radius-row);
    background: transparent;
    color: var(--color-text);
    font: inherit;
    font-size: var(--text-body);
    text-align: start;
    cursor: default;
  }

  .item[data-depth="1"] {
    padding-inline-start: 36px;
    color: var(--color-muted);
  }

  .item:hover {
    background: var(--color-fill-hover);
  }

  .item[aria-current="page"] {
    background: var(--color-fill);
    color: var(--color-text);
    font-weight: 550;
  }

  .item:focus-visible {
    outline: 2px solid var(--color-ring);
    outline-offset: -2px;
  }

  .item :global(svg) {
    flex: none;
    color: var(--color-muted);
  }

  .dot {
    flex: none;
    inline-size: 6px;
    block-size: 6px;
    margin-inline: 4.5px;
    border-radius: var(--radius-capsule);
    background: var(--color-faint);
  }

  .label {
    flex: 1;
    min-inline-size: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .count {
    color: var(--color-faint);
    font-size: var(--text-label);
    font-variant-numeric: tabular-nums;
  }

  .empty {
    margin: 12px 10px 0;
    color: var(--color-faint);
    font-size: var(--text-label);
  }
</style>
