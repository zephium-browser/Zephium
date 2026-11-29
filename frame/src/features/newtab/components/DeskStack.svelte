<script lang="ts">
  import { DeskIcon } from "@hugeicons/core-free-icons";
  import Icon from "$shared/ui/Icon";
  import { STACK } from "../lib/layout";

  let {
    name,
    meta,
    picture = null,
    onopen,
    onkeydown,
  }: {
    name: string;
    /** What is on it and when it was last used, in a few words. */
    meta: string;
    /** Its most recent page's picture; null draws the desk's own plate. */
    picture?: string | null;
    onopen: () => void;
    onkeydown?: (event: KeyboardEvent) => void;
  } = $props();

  let loaded = $state<string | null>(null);
  let broken = $state<string | null>(null);
  let drawn = $derived(picture && picture !== broken ? picture : null);
</script>

<!-- Only the top plate carries a picture: the two under it show a sliver of
     their edge, so they are plain plates and decode nothing. -->
<button
  type="button"
  class="stack"
  style:--stack-w={`${STACK.width}px`}
  style:--stack-h={`${STACK.height}px`}
  style:--stack-step={`${STACK.step}px`}
  style:--stack-inset={`${STACK.inset}px`}
  onclick={onopen}
  {onkeydown}
>
  <span class="plates" aria-hidden="true">
    <span class="plate back"></span>
    <span class="plate middle"></span>
    <span
      class="plate top"
      data-picture={drawn ? (loaded === drawn ? "shown" : "loading") : "none"}
    >
      {#if drawn}<img
          src={drawn}
          alt=""
          width={STACK.width}
          height={STACK.height}
          decoding="async"
          draggable="false"
          onload={() => (loaded = drawn)}
          onerror={() => (broken = drawn)}
        />{:else}<Icon icon={DeskIcon} size={22} />{/if}
    </span>
  </span>
  <span class="name">{name}</span>
  <span class="meta">{meta}</span>
</button>

<style>
  .stack {
    display: grid;
    justify-items: center;
    inline-size: var(--stack-w);
    padding: 0;
    border: 0;
    border-radius: var(--radius-control);
    background: none;
    color: inherit;
    font: inherit;
    text-align: center;
    cursor: default;
    outline: none;
    transition: translate var(--motion-fast) var(--ease-out);
  }

  .stack:hover {
    translate: 0 -2px;
  }

  .plates {
    position: relative;
    inline-size: 100%;
    block-size: calc(var(--stack-h) + 2 * var(--stack-step));
  }

  /* Each plate is solid; the ones behind step into shade, so their edges
     read as depth in either theme without a line drawn round anything. */
  .plate {
    position: absolute;
    inset-block-start: 0;
    inset-inline: 0;
    block-size: var(--stack-h);
    overflow: hidden;
    border-radius: var(--radius-control);
  }

  .middle {
    inset-block-start: var(--stack-step);
    inset-inline: var(--stack-inset);
    background: color-mix(in oklab, var(--color-surface), black 9%);
  }

  .back {
    inset-block-start: calc(2 * var(--stack-step));
    inset-inline: calc(2 * var(--stack-inset));
    background: color-mix(in oklab, var(--color-surface), black 18%);
  }

  .top {
    display: grid;
    place-items: center;
    background: var(--color-surface);
    color: var(--color-faint);
  }

  .stack:focus-visible .top {
    outline: 2px solid var(--color-ring);
    outline-offset: 2px;
  }

  .top img {
    position: absolute;
    inset: 0;
    inline-size: 100%;
    block-size: 100%;
    object-fit: cover;
    object-position: top;
    opacity: 0;
    transition: opacity var(--motion-fast) var(--ease-out);
  }

  .top[data-picture="shown"] img {
    opacity: 1;
  }

  .name,
  .meta {
    max-inline-size: 100%;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .name {
    margin-block-start: 10px;
    color: var(--color-text);
    font-size: 13px;
    font-weight: 600;
    line-height: 18px;
  }

  .meta {
    color: var(--color-muted);
    font-size: 12px;
    line-height: 16px;
    font-variant-numeric: tabular-nums;
  }

  @media (prefers-reduced-motion: reduce) {
    .stack,
    .top img {
      transition: none;
    }

    .stack:hover {
      translate: none;
    }
  }

  :global(:root[data-reduce-motion="true"]) :is(.stack, .top img) {
    transition: none;
  }

  :global(:root[data-reduce-motion="true"]) .stack:hover {
    translate: none;
  }

  @media (forced-colors: active) {
    .plate {
      border: 1px solid CanvasText;
    }
  }
</style>
