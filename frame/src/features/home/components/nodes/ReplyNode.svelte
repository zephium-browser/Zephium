<script lang="ts">
  import { getContext } from "svelte";
  import { canvasFar } from "$shared/canvas";
  import { Shimmer } from "$shared/ui/presence";
  import * as m from "$shared/i18n/messages";
  import { homeTop, type HomeTop } from "../../lib/context";
  import type { HomeNode } from "../../lib/layout";
  import { nodeStop } from "../../lib/node";

  let { id, data }: { id: string; data: { item: Extract<HomeNode, { kind: "reply" }> } } = $props();
  const top = getContext<HomeTop>(homeTop);
  const stop = nodeStop();
  const far = getContext<{ far: boolean } | undefined>(canvasFar);
  let reply = $derived(data.item.request.reply);
</script>

{#if reply}
  <!-- The answer, set on the desk as words: the head of what the request made. -->
  <div
    class="reply"
    class:arrive={top.arrived(id)}
    class:selected={top.selected(id)}
    class:far={far?.far}
    role="button"
    tabindex="-1"
    aria-label={`${reply.headline}. ${reply.text}`}
    aria-pressed={top.selected(id)}
    style:inline-size={`${data.item.box.width}px`}
    style:block-size={`${data.item.box.height}px`}
    {@attach stop(id)}
  >
    <span class="headline" dir="auto">{reply.headline}</span>
    {#if !far?.far}
      <span class="text" dir="auto">{reply.text}</span>
      {#if reply.figures.length}<dl class="figures">
          {#each reply.figures as figure, n (n)}
            <div dir="auto">
              <dt>{figure.label}</dt>
              <dd>
                {figure.value}{#if figure.note}<span class="note">{figure.note}</span>{/if}
              </dd>
            </div>
          {/each}
        </dl>{/if}
      {#if reply.points.length}<ul class="points">
          {#each reply.points as point, n (n)}<li class="text" dir="auto">{point}</li>{/each}
        </ul>{/if}
    {/if}
  </div>
{:else}
  <div
    class="reply writing"
    style:inline-size={`${data.item.box.width}px`}
    style:block-size={`${data.item.box.height}px`}
  >
    <span class="said"><Shimmer text={m.agent_reply_writing()} /></span>
  </div>
{/if}

<style>
  .reply {
    box-sizing: border-box;
    display: flex;
    flex-direction: column;
    gap: 5px;
    padding: 6px 10px;
    border-radius: var(--home-node-radius);
    cursor: default;
  }

  .reply:global(.selected) {
    background: var(--home-object-soft);
  }

  .reply:not(.writing):hover {
    background: var(--home-object-soft);
  }

  .headline {
    display: -webkit-box;
    overflow: hidden;
    color: var(--color-text);
    font-size: 15px;
    font-weight: 650;
    letter-spacing: -0.012em;
    line-height: 19px;
    -webkit-box-orient: vertical;
    -webkit-line-clamp: 2;
    line-clamp: 2;
  }

  .text {
    display: -webkit-box;
    overflow: hidden;
    color: var(--color-muted);
    font-size: var(--text-label);
    line-height: 17px;
    -webkit-box-orient: vertical;
    -webkit-line-clamp: 3;
    line-clamp: 3;
  }

  .figures,
  .points,
  dd {
    margin: 0;
  }

  .figures,
  .points {
    display: grid;
    gap: 4px;
    color: var(--color-label-secondary);
    font-size: var(--text-label);
    line-height: 17px;
  }

  .figures div,
  .points li {
    max-block-size: 51px;
    overflow: hidden;
    overflow-wrap: anywhere;
  }

  .figures dt,
  .note {
    color: var(--color-muted);
    font-size: var(--text-caption);
  }

  .note {
    display: block;
  }

  .points {
    padding: 0;
  }

  .points li {
    padding-inline-start: 8px;
    -webkit-line-clamp: 2;
    line-clamp: 2;
  }

  .writing {
    justify-content: flex-start;
    padding-block-start: 10px;
  }

  .said {
    font-size: var(--text-label);
  }

  .far .headline {
    font-size: 20px;
    line-height: 24px;
    -webkit-line-clamp: 3;
    line-clamp: 3;
  }
</style>
