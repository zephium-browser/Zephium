<script lang="ts">
  import { getContext } from "svelte";
  import { canvasFar } from "$shared/canvas";
  import Icon from "$shared/ui/Icon";
  import * as m from "$shared/i18n/messages";
  import { homeTop, type HomeTop } from "../../lib/context";
  import type { HomeNode } from "../../lib/layout";
  import { KIND_MARK } from "../../lib/marks";
  import { nodeStop } from "../../lib/node";
  import Mark from "./Mark.svelte";
  import Sheet from "./Sheet.svelte";

  let { id, data }: { id: string; data: { item: Extract<HomeNode, { kind: "result" }> } } =
    $props();
  const top = getContext<HomeTop>(homeTop);
  const stop = nodeStop();
  const far = getContext<{ far: boolean } | undefined>(canvasFar);
  let item = $derived(data.item);
  let also = $derived(item.also);
  let image = $derived(top.icon(also.icon));
  let kind = $derived(KIND_MARK[also.kind]);
  const KIND_NAME = { page: null, discussion: m.home_discussion, video: m.home_video } as const;
</script>

<div
  class="result"
  class:arrive={top.arrived(id)}
  class:selected={top.selected(id)}
  class:far={far?.far}
  role="button"
  tabindex="-1"
  aria-label={also.title}
  aria-pressed={top.selected(id)}
  style:inline-size={`${item.box.width}px`}
  style:block-size={`${item.box.height}px`}
  {@attach stop(id)}
>
  <Mark {image} name={also.host} host={also.host} size={far?.far ? 36 : 20} />
  {#if !far?.far}
    <span class="words">
      <span class="title" dir="auto">{also.title}</span>
      <span class="host">
        {#if kind}<Icon icon={kind} size={11} /><span class="kind">{KIND_NAME[also.kind]?.()}</span
          >{/if}<span class="name" dir="auto">{also.host}</span>
      </span>
    </span>
  {/if}
  {#if also.preview || also.picture}
    <span class="thumb">
      <Sheet picture={also.picture} preview={also.preview} width={58} height={36}
        ><span></span></Sheet
      >
    </span>
  {/if}
</div>

<style>
  /* Another result: words on the ground where its line ends. */
  .result {
    box-sizing: border-box;
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 0 8px 0 10px;
    border-radius: var(--home-row-radius);
    color: var(--color-text);
    cursor: default;
  }

  .result:hover {
    background: var(--home-object-soft);
  }

  .far {
    justify-content: center;
  }

  .words {
    display: grid;
    flex: 1;
    gap: 1px;
    min-inline-size: 0;
  }

  .title {
    overflow: hidden;
    font-size: var(--text-body);
    font-weight: 550;
    line-height: 17px;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .host {
    display: flex;
    align-items: center;
    gap: 4px;
    min-inline-size: 0;
    color: var(--color-faint);
    font-size: var(--text-caption);
    line-height: 14px;
  }

  .kind::after {
    content: "·";
    padding-inline-start: 4px;
  }

  .name {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .thumb {
    --home-sheet-radius: var(--radius-inset);

    display: block;
    flex: none;
  }

  .far .thumb {
    display: none;
  }
</style>
