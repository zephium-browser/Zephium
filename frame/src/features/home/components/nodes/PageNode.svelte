<script lang="ts">
  import { getContext } from "svelte";
  import { canvasFar } from "$shared/canvas";
  import * as m from "$shared/i18n/messages";
  import { homeTop, type HomeTop } from "../../lib/context";
  import { SIZE, type HomeNode } from "../../lib/layout";
  import { nodeStop } from "../../lib/node";
  import { colourOf } from "../../lib/tint";
  import Mark from "./Mark.svelte";
  import Sheet from "./Sheet.svelte";

  let { id, data }: { id: string; data: { item: Extract<HomeNode, { kind: "page" }> } } = $props();
  const top = getContext<HomeTop>(homeTop);
  const stop = nodeStop();
  const far = getContext<{ far: boolean } | undefined>(canvasFar);
  let page = $derived(data.item.page);
  let image = $derived(top.icon(page.icon));
  let colour = $derived(image ? colourOf(image) : null);
</script>

<div
  class="page"
  class:arrive={top.arrived(id)}
  role="button"
  tabindex="-1"
  aria-label={page.title}
  aria-pressed={top.selected(id)}
  style:inline-size={`${data.item.box.width}px`}
  style:block-size={`${data.item.box.height}px`}
  {@attach stop(id)}
>
  <span class="frame" class:selected={top.selected(id)}>
    <Sheet
      picture={page.picture}
      width={SIZE.page.width}
      height={SIZE.page.sheet}
      host={page.host}
      {colour}
    >
      <span class="face"><Mark {image} name={page.host} host={page.host} size={30} /></span>
    </Sheet>
    {#if page.tab}<span class="live" aria-label={m.home_page_open()}></span>{/if}
  </span>
  {#if !far?.far}
    <span class="caption">
      <span class="title" dir="auto">{page.title}</span>
      <span class="host" dir="auto">{page.host}</span>
    </span>
  {/if}
</div>

<style>
  .page {
    display: flex;
    flex-direction: column;
    gap: 7px;
    cursor: default;
  }

  .frame {
    position: relative;
    display: block;
    border-radius: var(--home-sheet-radius);
  }

  .face {
    position: absolute;
    inset: 0;
    display: flex;
    align-items: center;
    justify-content: center;
  }

  /* Still open in a tab. */
  .live {
    position: absolute;
    inset-block-start: 8px;
    inset-inline-end: 8px;
    inline-size: 7px;
    block-size: 7px;
    border-radius: var(--radius-capsule);
    background: var(--color-success);
    box-shadow: 0 0 0 2px var(--home-object);
  }

  .caption {
    display: grid;
    gap: 1px;
    min-inline-size: 0;
    padding-inline: 2px;
  }

  .title,
  .host {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .title {
    color: var(--color-label-secondary);
    font-size: var(--text-label);
    font-weight: 550;
    line-height: 16px;
  }

  .host {
    color: var(--color-faint);
    font-size: var(--text-caption);
    line-height: 14px;
  }
</style>
