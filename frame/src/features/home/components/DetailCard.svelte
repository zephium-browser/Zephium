<script lang="ts">
  import type { Rect } from "$shared/canvas";
  import * as m from "$shared/i18n/messages";
  import { detailAt, detailKeeps, detailOf } from "../lib/detail";
  import type { HomeNode } from "../lib/layout";

  let {
    node,
    nodes,
    parents,
    room,
    onScreen,
  }: {
    node: HomeNode;
    nodes: ReadonlyMap<string, HomeNode>;
    parents: ReadonlyMap<string, string>;
    /** Where on screen it may stand. */
    room: Rect;
    onScreen: (box: Rect) => Rect;
  } = $props();
  const WIDTH = 300;
  // Its padding, outside the measured body.
  const PAD = 25;
  let height = $state(195);
  let detail = $derived(detailOf(node));
  let at = $derived(
    detailAt(
      detailKeeps(node.id, nodes, parents).map(onScreen),
      { width: WIDTH, height: height + PAD, least: 200 },
      room,
    ),
  );
</script>

<!-- What a selected part of the agent's work holds: pinned beside it, the
     same surface as the pointer's card, never a panel of its own. -->
{#if detail}<section
    class="detail"
    aria-label={detail.title}
    style:left={`${at.x}px`}
    style:top={`${at.y}px`}
    style:inline-size={`${WIDTH}px`}
    style:max-block-size={`${at.height}px`}
  >
    <div bind:clientHeight={height}>
      <p class="kind">{detail.kind}</p>
      <p class="title" dir="auto">{detail.title}</p>
      {#if detail.note}<p class="note" dir="auto">{detail.note}</p>{/if}
      {#if detail.steps.length}
        <h3>{m.agent_detail_steps()}</h3>
        <ol>
          {#if detail.earlier}<li class="earlier">
              {m.agent_detail_more({ count: detail.earlier })}
            </li>{/if}
          {#each detail.steps as step, n (n)}<li dir="auto">{step}</li>{/each}
        </ol>
      {/if}
      {#if detail.sources.length}
        <h3>{m.agent_detail_sources()}</h3>
        <ul>
          {#each detail.sources as source, n (n)}<li dir="auto">
              <span class="source">{source.title}</span><span class="host">{source.host}</span>
            </li>{/each}
        </ul>
      {/if}
      {#if detail.usage}<p class="usage">{detail.usage}</p>{/if}
    </div>
  </section>{/if}

<style>
  .detail {
    position: absolute;
    z-index: 4;
    box-sizing: border-box;
    max-block-size: 420px;
    padding: 12px 14px 13px;
    overflow-y: auto;
    border-radius: var(--radius-card);
    background: var(--color-raised);
    box-shadow: var(--shadow-popover);
    color: var(--color-text);
    overscroll-behavior: contain;
    animation: show var(--motion-fast) var(--ease-out);
  }

  p,
  h3,
  ol,
  ul {
    margin: 0;
  }

  .kind {
    color: var(--color-faint);
    font-size: var(--text-caption);
    line-height: 15px;
  }

  .title {
    font-size: var(--text-body);
    font-weight: 600;
    line-height: 18px;
  }

  .note {
    margin-block-start: 4px;
    color: var(--color-muted);
    font-size: var(--text-label);
    line-height: 17px;
  }

  h3 {
    margin-block: 12px 4px;
    color: var(--color-faint);
    font-size: var(--text-caption);
    font-weight: 600;
    line-height: 15px;
  }

  ol,
  ul {
    display: grid;
    gap: 3px;
    padding: 0;
    list-style: none;
  }

  li {
    color: var(--color-label-secondary);
    font-size: var(--text-label);
    line-height: 17px;
  }

  .earlier {
    color: var(--color-faint);
  }

  ul li {
    display: flex;
    gap: 6px;
    min-inline-size: 0;
  }

  .source {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .host {
    flex: none;
    color: var(--color-faint);
  }

  .usage {
    margin-block-start: 12px;
    color: var(--color-faint);
    font-size: var(--text-caption);
    font-variant-numeric: tabular-nums;
  }

  @keyframes show {
    from {
      opacity: 0;
    }
  }

  @media (prefers-reduced-motion: reduce) {
    .detail {
      animation: none;
    }
  }

  :global(:root[data-reduce-motion="true"]) .detail {
    animation: none;
  }
</style>
