<script lang="ts">
  import { getContext } from "svelte";
  import { Cancel01Icon } from "@hugeicons/core-free-icons";
  import { canvasFar } from "$shared/canvas";
  import EngineMark from "$shared/ui/EngineMark";
  import Icon from "$shared/ui/Icon";
  import * as m from "$shared/i18n/messages";
  import { homeTop, type HomeTop } from "../../lib/context";
  import type { HomeNode } from "../../lib/layout";
  import { nodeStop } from "../../lib/node";
  import { clockOf } from "../../lib/time";

  let { id, data }: { id: string; data: { item: Extract<HomeNode, { kind: "request" }> } } =
    $props();
  const top = getContext<HomeTop>(homeTop);
  const stop = nodeStop();
  const far = getContext<{ far: boolean } | undefined>(canvasFar);
  let search = $derived(data.item.search);
  let saved = $derived(top.saved(search.id));
  function keys(event: KeyboardEvent) {
    if (event.key !== "Delete" && event.key !== "Backspace") return;
    event.preventDefault();
    event.stopPropagation();
    top.intent({ kind: "forget", search: search.id });
  }
</script>

<div class="node" class:arrive={top.arrived(id)}>
  <div
    class="request"
    class:far={far?.far}
    class:selected={top.selected(id)}
    role="button"
    tabindex="-1"
    aria-label={m.home_request({ text: search.text })}
    aria-pressed={top.selected(id)}
    style:inline-size={`${data.item.box.width}px`}
    style:block-size={`${data.item.box.height}px`}
    {@attach stop(id)}
    onkeydown={keys}
  >
    <span class="text" dir="auto">{search.text}</span>
    <span class="meta">
      {#if search.engine}<EngineMark engine={search.engine} size={14} />{/if}
      <span class="time">{clockOf(search.at)}</span>
      {#if saved === "unsaved"}<span class="unsaved" title={m.home_unsaved()}
          ><span class="sr-only">{m.home_unsaved()}</span></span
        >{:else if saved === "failed"}<span class="unread">{m.home_unreadable()}</span>{/if}
    </span>
  </div>
  {#if !far?.far}
    <button
      type="button"
      class="forget"
      tabindex="-1"
      aria-label={m.home_forget({ text: search.text })}
      onclick={(event) => {
        event.stopPropagation();
        top.intent({ kind: "forget", search: search.id });
      }}><Icon icon={Cancel01Icon} size={12} /></button
    >
  {/if}
</div>

<style>
  .node {
    position: relative;
  }

  /* What was asked, in the person's own words: a heading on the desk, with
     the thread leaving from where the words end. */
  .request {
    box-sizing: border-box;
    display: flex;
    flex-direction: column;
    align-items: flex-end;
    justify-content: center;
    gap: 3px;
    padding: 0 12px 0 28px;
    border-radius: var(--home-node-radius);
    color: var(--color-text);
    text-align: end;
    cursor: default;
  }

  .request:global(.selected) {
    background: var(--home-object-soft);
  }

  .text {
    display: -webkit-box;
    overflow: hidden;
    font-size: 16px;
    font-weight: 650;
    letter-spacing: -0.015em;
    line-height: 20px;
    -webkit-box-orient: vertical;
    -webkit-line-clamp: 2;
    line-clamp: 2;
  }

  .meta {
    display: flex;
    align-items: center;
    gap: 5px;
    color: var(--color-faint);
    font-size: var(--text-caption);
    font-variant-numeric: tabular-nums;
    line-height: 14px;
  }

  /* Drawn, and not yet kept: a ring waiting to be filled. */
  .unsaved {
    inline-size: 7px;
    block-size: 7px;
    margin-inline-start: 1px;
    border: 1.25px solid var(--color-faint);
    border-radius: var(--radius-capsule);
  }

  .unread::before {
    content: "·";
    margin-inline-end: 5px;
  }

  /* Seen from far, the words are all a request is drawn by, and larger. */
  .far .text {
    font-size: 24px;
    line-height: 28px;
  }

  .far .meta {
    display: none;
  }

  /* Taking a search off the desk: there when the pointer or focus is on it. */
  .forget {
    position: absolute;
    inset-block-start: calc(50% - 11px);
    inset-inline-start: 2px;
    display: grid;
    place-items: center;
    inline-size: 22px;
    block-size: 22px;
    padding: 0;
    border: 0;
    border-radius: var(--radius-capsule);
    background: transparent;
    color: var(--color-faint);
    cursor: default;
    opacity: 0;
    transition: opacity var(--motion-fast) ease;
  }

  .forget:hover {
    background: var(--color-fill);
    color: var(--color-text);
  }

  .node:hover .forget,
  .node:focus-within .forget {
    opacity: 1;
  }

  @media (prefers-reduced-motion: reduce) {
    .forget {
      transition: none;
    }
  }

  :global(:root[data-reduce-motion="true"]) .forget {
    transition: none;
  }
</style>
