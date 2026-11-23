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
  <Mark {image} name={also.host} host={also.host} size={far?.far ? 36 : 22} />
  {#if !far?.far}
    <span class="words">
      <span class="title" dir="auto">{also.title}</span>
      <span class="host">
        {#if kind}<Icon icon={kind} size={11} /><span class="kind">{KIND_NAME[also.kind]?.()}</span
          >{/if}<span class="name" dir="auto">{also.host}</span>
      </span>
    </span>
  {/if}
  {#if also.picture}
    <span class="thumb">
      <Sheet picture={also.picture} width={72} height={44} host={also.host}><span></span></Sheet>
    </span>
  {/if}
</div>

<style>
  .result {
    box-sizing: border-box;
    display: flex;
    align-items: center;
    gap: 11px;
    padding: 0 10px 0 12px;
    border-radius: var(--home-node-radius);
    background: var(--home-object);
    box-shadow: var(--shadow-home-object);
    color: var(--color-text);
    cursor: default;
  }

  .far {
    justify-content: center;
  }

  .words {
    display: grid;
    flex: 1;
    gap: 2px;
    min-inline-size: 0;
  }

  .title {
    display: -webkit-box;
    overflow: hidden;
    font-size: 12.5px;
    font-weight: 550;
    line-height: 16px;
    -webkit-box-orient: vertical;
    -webkit-line-clamp: 2;
    line-clamp: 2;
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
