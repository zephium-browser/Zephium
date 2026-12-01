<script lang="ts">
  import { getContext } from "svelte";
  import { focusStop } from "$shared/canvas";
  import * as m from "$shared/i18n/messages";
  import { homeTop, type HomeTop } from "../../lib/context";
  import { namedPlaces, SIZE, type HomeNode } from "../../lib/layout";
  import { clockOf } from "../../lib/time";
  import Mark from "./Mark.svelte";

  let { id, data }: { id: string; data: { item: Extract<HomeNode, { kind: "folded" }> } } =
    $props();
  const top = getContext<HomeTop>(homeTop);
  const at = focusStop();
  let search = $derived(data.item.search);
  let saved = $derived(top.saved(search.id));
  // Where the person went from it; before they went anywhere, the site it found.
  let marks = $derived(
    (search.pages.length
      ? search.pages.map((page) => ({
          key: `o${page.id}`,
          host: page.host,
          image: top.icon(page.icon),
        }))
      : namedPlaces(search).map((place) => ({
          key: `p${place.id}`,
          host: place.host,
          image: top.mark(place) ?? top.icon(place.icon),
        }))
    ).slice(0, 6),
  );
  function keys(event: KeyboardEvent) {
    if (event.key === " ") event.preventDefault();
    if (event.key !== "Delete" && event.key !== "Backspace") return;
    event.preventDefault();
    event.stopPropagation();
    top.intent({ kind: "forget", search: search.id });
  }
</script>

<div
  role="button"
  tabindex="-1"
  class="folded"
  class:arrive={top.arrived(id)}
  aria-expanded="false"
  aria-label={m.home_request({ text: search.text })}
  style:inline-size={`${data.item.box.width}px`}
  style:block-size={`${data.item.box.height}px`}
  {@attach at(`s:${search.id}`)}
  onclick={() => top.activate(`s:${search.id}`)}
  onkeydown={keys}
  onkeyup={(event) => {
    if (event.key === " ") top.activate(`s:${search.id}`);
  }}
>
  <span class="text" dir="auto" style:inline-size={`${SIZE.request.width}px`}>{search.text}</span>
  <span class="trail">
    <span class="time">{clockOf(search.at)}</span>
    {#if saved === "unsaved"}<span class="unsaved" title={m.home_unsaved()}
        ><span class="sr-only">{m.home_unsaved()}</span></span
      >{/if}
    {#if saved === "failed"}<span class="unread">{m.home_unreadable()}</span
      >{:else}{#each marks as mark (mark.key)}<Mark
          image={mark.image}
          name={mark.host}
          host={mark.host}
          size={16}
        />{/each}{/if}
  </span>
</div>

<style>
  /* A search that is not the one open: its words where a request's words
     stand, and the marks of what grew from it where its tree would start. */
  .folded {
    box-sizing: border-box;
    display: flex;
    align-items: center;
    gap: 28px;
    padding: 0;
    border: 0;
    border-radius: var(--home-node-radius);
    background: transparent;
    color: var(--color-muted);
    font: inherit;
    cursor: default;
    transition:
      background-color var(--motion-instant) var(--ease-smooth),
      color var(--motion-instant) var(--ease-smooth);
  }

  .folded:hover {
    background: var(--home-object-soft);
    color: var(--color-text);
  }

  .text {
    box-sizing: border-box;
    flex: none;
    overflow: hidden;
    padding-inline: 28px 12px;
    font-size: 15px;
    font-weight: 600;
    letter-spacing: -0.01em;
    text-align: end;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .trail {
    display: flex;
    align-items: center;
    gap: 5px;
    min-inline-size: 0;
  }

  .time {
    min-inline-size: 58px;
    text-align: end;
    margin-inline-end: 3px;
    color: var(--color-faint);
    font-size: var(--text-caption);
    font-variant-numeric: tabular-nums;
  }

  .unsaved {
    flex: none;
    inline-size: 7px;
    block-size: 7px;
    margin-inline: 1px 3px;
    border: 1.25px solid var(--color-faint);
    border-radius: var(--radius-capsule);
  }

  .unread {
    color: var(--color-faint);
    font-size: var(--text-caption);
  }

  @media (prefers-reduced-motion: reduce) {
    .folded {
      transition: none;
    }
  }

  :global(:root[data-reduce-motion="true"]) .folded {
    transition: none;
  }
</style>
