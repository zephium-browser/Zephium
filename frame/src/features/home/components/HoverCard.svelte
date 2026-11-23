<script lang="ts">
  import type { Tip } from "../lib/tip";

  let { tip, x, y }: { tip: Tip; x: number; y: number } = $props();
</script>

<div class="hover" role="tooltip" style:left={`${x}px`} style:top={`${y}px`}>
  <p class="kind">{tip.kind}</p>
  <p class="title" dir="auto">{tip.title}</p>
  {#if tip.host}<p class="host" dir="auto">{tip.host}</p>{/if}
  {#if tip.note}<p class="note">{tip.note}</p>{/if}
  {#if tip.known.length}
    <ul>
      {#each tip.known as section (section.id)}<li dir="auto">{section.label}</li>{/each}
    </ul>
  {/if}
</div>

<style>
  .hover {
    position: absolute;
    z-index: 4;
    box-sizing: border-box;
    inline-size: max-content;
    max-inline-size: 280px;
    padding: 10px 13px 11px;
    border-radius: var(--radius-card);
    background: var(--color-raised);
    box-shadow: var(--shadow-popover);
    color: var(--color-text);
    pointer-events: none;
    animation: show var(--motion-fast) var(--ease-out);
  }

  p {
    margin: 0;
  }

  .kind {
    color: var(--color-faint);
    font-size: var(--text-caption);
    line-height: 15px;
  }

  .title {
    display: -webkit-box;
    overflow: hidden;
    font-size: var(--text-body);
    font-weight: 600;
    line-height: 17px;
    -webkit-box-orient: vertical;
    -webkit-line-clamp: 3;
    line-clamp: 3;
  }

  .host {
    overflow: hidden;
    color: var(--color-muted);
    font-size: var(--text-label);
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .note {
    margin-block-start: 6px;
    color: var(--color-muted);
    font-size: var(--text-label);
    line-height: 16px;
  }

  ul {
    display: flex;
    flex-wrap: wrap;
    gap: 4px;
    margin: 8px 0 0;
    padding: 0;
    list-style: none;
  }

  li {
    max-inline-size: 100%;
    padding: 2px 8px;
    overflow: hidden;
    border-radius: var(--radius-capsule);
    background: var(--color-fill);
    color: var(--color-label-secondary);
    font-size: var(--text-caption);
    line-height: 16px;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  @keyframes show {
    from {
      opacity: 0;
    }
  }

  @media (prefers-reduced-motion: reduce) {
    .hover {
      animation: none;
    }
  }

  :global(:root[data-reduce-motion="true"]) .hover {
    animation: none;
  }
</style>
