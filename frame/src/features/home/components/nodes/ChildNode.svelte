<script lang="ts">
  import { getContext } from "svelte";
  import { canvasFar } from "$shared/canvas";
  import * as m from "$shared/i18n/messages";
  import { homeTop, type HomeTop } from "../../lib/context";
  import type { HomeNode } from "../../lib/layout";
  import { nodeStop } from "../../lib/node";

  let { id, data }: { id: string; data: { item: Extract<HomeNode, { kind: "child" }> } } = $props();
  const top = getContext<HomeTop>(homeTop);
  const stop = nodeStop();
  const far = getContext<{ far: boolean } | undefined>(canvasFar);
  let item = $derived(data.item);
</script>

<div
  class="child"
  class:arrive={top.arrived(id)}
  class:selected={top.selected(id)}
  role="button"
  tabindex="-1"
  aria-label={item.row.label}
  aria-pressed={top.selected(id)}
  aria-current={item.marked ? "true" : undefined}
  style:inline-size={`${item.box.width}px`}
  style:block-size={`${item.box.height}px`}
  {@attach stop(id)}
>
  <span class="bud" aria-hidden="true"></span>
  {#if !far?.far}
    <span class="label" dir="auto">{item.row.label}</span>
    {#if item.row.host}<span class="host" dir="auto">{item.row.host}</span>{/if}
    {#if item.row.opened || item.marked}<span class="seen" aria-label={m.home_opened()}></span>{/if}
  {/if}
</div>

<style>
  /* A step below its section: words on the ground where its line ends, no sheet of their own. */
  .child {
    box-sizing: border-box;
    display: flex;
    align-items: center;
    gap: 9px;
    padding: 0 12px 0 0;
    border-radius: var(--home-child-radius);
    color: var(--color-label-secondary);
    font-size: var(--text-label);
    line-height: 16px;
    cursor: default;
  }

  .child:hover {
    background: var(--home-object-soft);
  }

  .child.selected {
    background: var(--home-object);
  }

  .bud {
    flex: none;
    inline-size: 5px;
    block-size: 5px;
    margin-inline-start: -2.5px;
    border-radius: var(--radius-capsule);
    background: var(--home-line-lit);
  }

  .label {
    min-inline-size: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .host {
    flex: 1 1 0;
    min-inline-size: 20px;
    overflow: hidden;
    color: var(--color-faint);
    font-size: var(--text-caption);
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .seen {
    flex: none;
    inline-size: 5px;
    block-size: 5px;
    margin-inline-start: auto;
    border-radius: var(--radius-capsule);
    background: var(--color-muted);
  }
</style>
