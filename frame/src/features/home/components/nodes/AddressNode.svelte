<script lang="ts">
  import { getContext } from "svelte";
  import { homeTop, type HomeTop } from "../../lib/context";
  import type { HomeNode } from "../../lib/layout";
  import { nodeStop } from "../../lib/node";
  import Mark from "./Mark.svelte";
  import Sheet from "./Sheet.svelte";

  let { id, data }: { id: string; data: { item: Extract<HomeNode, { kind: "address" }> } } =
    $props();
  const top = getContext<HomeTop>(homeTop);
  const stop = nodeStop();
  let entry = $derived(data.item.entry);
  function keys(event: KeyboardEvent) {
    if (event.key !== "Delete" && event.key !== "Backspace") return;
    event.preventDefault();
    event.stopPropagation();
    top.intent({ kind: "forget", search: entry.id });
  }
</script>

<div
  class="address"
  class:arrive={top.arrived(id)}
  class:selected={top.selected(data.item.id)}
  role="button"
  tabindex="-1"
  aria-label={entry.title || entry.host}
  aria-pressed={top.selected(data.item.id)}
  style:inline-size={`${data.item.box.width}px`}
  style:block-size={`${data.item.box.height}px`}
  {@attach stop(data.item.id)}
  onkeydown={keys}
>
  {#snippet mark()}
    <Mark image={top.icon(entry.icon)} name={entry.host} host={entry.host} size={22} />
  {/snippet}
  {#if entry.preview || entry.picture}
    <Sheet picture={entry.picture} preview={entry.preview} width={40} height={28}>
      {@render mark()}
    </Sheet>
  {:else}
    {@render mark()}
  {/if}
  <span class="words">
    <span class="title" dir="auto">{entry.title || entry.host}</span>
    {#if entry.title}<span class="host" dir="auto">{entry.host}</span>{/if}
  </span>
</div>

<style>
  .address {
    box-sizing: border-box;
    display: flex;
    align-items: center;
    gap: 11px;
    padding: 0 14px 0 12px;
    border-radius: var(--home-node-radius);
    background: var(--home-object);
    box-shadow: var(--shadow-home-object);
    color: var(--color-text);
    cursor: default;
  }

  .words {
    display: grid;
    min-inline-size: 0;
  }

  .title,
  .host {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .title {
    font-size: var(--text-body);
    font-weight: 550;
    line-height: 17px;
  }

  .host {
    color: var(--color-faint);
    font-size: var(--text-caption);
  }
</style>
