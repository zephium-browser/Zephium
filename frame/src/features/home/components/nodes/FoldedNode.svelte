<script lang="ts">
  import { getContext } from "svelte";
  import { focusStop } from "$shared/canvas";
  import * as m from "$shared/i18n/messages";
  import { homeTop, type HomeTop } from "../../lib/context";
  import { namedPlaces, type HomeNode } from "../../lib/layout";
  import { clockOf } from "../../lib/time";
  import Mark from "./Mark.svelte";

  let { id, data }: { id: string; data: { item: Extract<HomeNode, { kind: "folded" }> } } =
    $props();
  const top = getContext<HomeTop>(homeTop);
  const at = focusStop();
  let search = $derived(data.item.search);
  // What grew from it, by its marks: its sites, then its results.
  let marks = $derived(
    [
      ...namedPlaces(search).map((place) => ({
        key: `p${place.id}`,
        host: place.host,
        image: top.mark(place) ?? top.icon(place.icon),
      })),
      ...search.also.map((also) => ({
        key: `a${also.id}`,
        host: also.host,
        image: top.icon(also.icon),
      })),
      ...search.pages.map((page) => ({
        key: `o${page.id}`,
        host: page.host,
        image: top.icon(page.icon),
      })),
    ].slice(0, 5),
  );
  function keys(event: KeyboardEvent) {
    if (event.key !== "Delete" && event.key !== "Backspace") return;
    event.preventDefault();
    event.stopPropagation();
    top.intent({ kind: "forget", search: search.id });
  }
</script>

<button
  type="button"
  class="folded"
  class:arrive={top.arrived(id)}
  aria-expanded="false"
  aria-label={m.home_request({ text: search.text })}
  style:inline-size={`${data.item.box.width}px`}
  style:block-size={`${data.item.box.height}px`}
  {@attach at(`s:${search.id}`)}
  onclick={() => top.activate(`s:${search.id}`)}
  onkeydown={keys}
>
  <span class="words">
    <span class="text" dir="auto">{search.text}</span>
    <span class="time">{clockOf(search.at)}</span>
  </span>
  <span class="marks">
    {#each marks as mark (mark.key)}<Mark
        image={mark.image}
        name={mark.host}
        host={mark.host}
        size={16}
      />{/each}
  </span>
</button>

<style>
  /* An earlier search, closed: its words and the marks of what grew from it. */
  .folded {
    box-sizing: border-box;
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 0 12px 0 16px;
    border: 0;
    border-radius: var(--home-node-radius);
    background: var(--home-object-soft);
    box-shadow: var(--shadow-home-soft);
    color: var(--color-text);
    font: inherit;
    text-align: start;
    cursor: default;
  }

  .folded:hover {
    background: var(--home-object);
  }

  .words {
    display: grid;
    flex: 1;
    min-inline-size: 0;
  }

  .text {
    overflow: hidden;
    font-size: var(--text-body);
    font-weight: 550;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .time {
    color: var(--color-faint);
    font-size: var(--text-caption);
    font-variant-numeric: tabular-nums;
  }

  .marks {
    display: flex;
    flex: none;
    gap: 3px;
  }
</style>
