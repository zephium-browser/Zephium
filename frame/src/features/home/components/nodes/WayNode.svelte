<script lang="ts">
  import { getContext } from "svelte";
  import { focusStop } from "$shared/canvas";
  import { homeTop, type HomeTop } from "../../lib/context";
  import type { HomeNode } from "../../lib/layout";
  import { requestSaid, wayOn } from "../../lib/agent";

  let { id, data }: { id: string; data: { item: Extract<HomeNode, { kind: "way" }> } } = $props();
  const top = getContext<HomeTop>(homeTop);
  const at = focusStop();
  let request = $derived(data.item.request);
  let way = $derived(wayOn(request));
  let said = $derived(requestSaid(request));
</script>

<!-- How a request ended, in full, and the one way on from it, under its words. -->
{#if way}
  <div
    class="way"
    class:arrive={top.arrived(id)}
    style:inline-size={`${data.item.box.width}px`}
    style:block-size={`${data.item.box.height}px`}
  >
    <p class="said" data-tone={said.tone}>{said.text}</p>
    <button
      type="button"
      {@attach at(id)}
      onclick={() => top.intent({ kind: "way", request: request.id })}>{way}</button
    >
  </div>
{/if}

<style>
  .way {
    display: flex;
    flex-direction: column;
    align-items: flex-end;
    gap: 6px;
    padding-inline: 12px 6px;
  }

  .said {
    display: -webkit-box;
    overflow: hidden;
    margin: 0;
    padding-inline-end: 6px;
    color: var(--color-muted);
    font-size: var(--text-label);
    line-height: 16px;
    text-align: end;
    -webkit-box-orient: vertical;
    -webkit-line-clamp: 2;
    line-clamp: 2;
  }

  .said[data-tone="ask"] {
    color: var(--color-accent);
    font-weight: 600;
  }

  button {
    flex: none;
    block-size: 24px;
    padding-inline: 10px;
    border: 0;
    border-radius: var(--radius-capsule);
    background: var(--color-fill);
    color: var(--color-label-secondary);
    font: inherit;
    font-size: var(--text-label);
    font-weight: 600;
    cursor: default;
  }

  button:hover {
    background: var(--color-fill-hover);
    color: var(--color-text);
  }
</style>
