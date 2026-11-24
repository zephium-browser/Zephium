<script lang="ts">
  import { getContext } from "svelte";
  import { canvasFar } from "$shared/canvas";
  import { Shimmer } from "$shared/ui/presence";
  import { homeTop, type HomeTop } from "../../lib/context";
  import type { HomeNode } from "../../lib/layout";
  import { nodeStop } from "../../lib/node";
  import { partSaid } from "../../lib/agent";

  let { id, data }: { id: string; data: { item: Extract<HomeNode, { kind: "part" }> } } = $props();
  const top = getContext<HomeTop>(homeTop);
  const stop = nodeStop();
  const far = getContext<{ far: boolean } | undefined>(canvasFar);
  let part = $derived(data.item.part);
  let said = $derived(partSaid(part));
  let settling = $derived(top.settling(data.item.request.id));
</script>

<!-- One part of the request: its name at the head of the pictures it goes through. -->
<div
  class="part"
  class:arrive={top.arrived(id)}
  class:selected={top.selected(id)}
  class:far={far?.far}
  role="button"
  tabindex="-1"
  aria-label={`${part.title}. ${said.text}`}
  aria-pressed={top.selected(id)}
  aria-busy={part.state === "working"}
  style:inline-size={`${data.item.box.width}px`}
  style:block-size={`${data.item.box.height}px`}
  {@attach stop(id)}
>
  <span class="title" dir="auto">{part.title}</span>
  {#if !far?.far}
    <span class="said" data-tone={said.tone} dir="auto"
      >{#if said.tone === "work" && !settling}<Shimmer
          text={said.text}
        />{:else}{said.text}{/if}</span
    >
  {/if}
</div>

<style>
  .part {
    box-sizing: border-box;
    display: flex;
    flex-direction: column;
    justify-content: center;
    gap: 2px;
    padding-inline: 10px;
    border-radius: var(--home-row-radius);
    cursor: default;
  }

  .part:hover,
  .part:global(.selected) {
    background: var(--home-object-soft);
  }

  /* A part's name takes two lines before it is cut. */
  .title {
    display: -webkit-box;
    overflow: hidden;
    -webkit-box-orient: vertical;
    -webkit-line-clamp: 2;
    line-clamp: 2;
    color: var(--color-label-secondary);
    font-size: var(--text-body);
    font-weight: 600;
    line-height: 17px;
  }

  .said {
    overflow: hidden;
    color: var(--color-muted);
    text-overflow: ellipsis;
    white-space: nowrap;
    font-size: var(--text-caption);
    line-height: 14px;
  }

  .said[data-tone="ask"] {
    color: var(--color-accent);
    font-weight: 600;
  }

  .said[data-tone="quiet"] {
    color: var(--color-faint);
  }

  .far .title {
    font-size: 18px;
    line-height: 22px;
  }
</style>
