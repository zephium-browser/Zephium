<script lang="ts">
  import { getContext } from "svelte";
  import { Search01Icon } from "@hugeicons/core-free-icons";
  import { focusStop } from "$shared/canvas";
  import EngineMark from "$shared/ui/EngineMark";
  import Icon from "$shared/ui/Icon";
  import * as m from "$shared/i18n/messages";
  import { homeTop, type HomeTop } from "../../lib/context";
  import { namedPlaces, type HomeNode } from "../../lib/layout";
  import Mark from "./Mark.svelte";

  let { id, data }: { id: string; data: { item: Extract<HomeNode, { kind: "folded" }> } } =
    $props();
  const top = getContext<HomeTop>(homeTop);
  const at = focusStop();
  let search = $derived(data.item.search);
  let saved = $derived(top.saved(search.id));
  // Where the person went from it; before they went anywhere, the sites it found.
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
    ).slice(0, 3),
  );
  let stop = $derived(`s:${search.id}`);
  function keys(event: KeyboardEvent) {
    if (event.key === " ") event.preventDefault();
    if (event.key !== "Delete" && event.key !== "Backspace") return;
    event.preventDefault();
    event.stopPropagation();
    top.intent({ kind: "forget", search: search.id });
  }
</script>

<!-- A search folded into the column: the same chip a folded map stands as. -->
<div class="chip-row" style:block-size={`${data.item.box.height}px`}>
  <div
    role="button"
    tabindex="-1"
    class="chip"
    class:arrive={top.arrived(id)}
    aria-expanded="false"
    aria-label={m.home_request({ text: search.text })}
    style:max-inline-size={`${data.item.box.width}px`}
    {@attach at(stop)}
    onclick={() => top.activate(stop)}
    onkeydown={keys}
    onkeyup={(event) => {
      if (event.key === " ") top.activate(stop);
    }}
  >
    {#if search.engine}<EngineMark engine={search.engine} size={14} />{:else}<span
        class="glyph"
        aria-hidden="true"><Icon icon={Search01Icon} size={14} /></span
      >{/if}
    <span class="text" dir="auto">{search.text}</span>
    {#if saved === "failed"}<span class="quiet">{m.home_unreadable()}</span
      >{:else if marks.length}<span class="marks" aria-hidden="true"
        >{#each marks as mark (mark.key)}<Mark
            image={mark.image}
            name={mark.host}
            host={mark.host}
            size={16}
          />{/each}</span
      >{/if}
    {#if saved === "unsaved"}<span class="unsaved" title={m.home_unsaved()}
        ><span class="sr-only">{m.home_unsaved()}</span></span
      >{/if}
  </div>
</div>

<style>
  .chip-row {
    display: flex;
    align-items: center;
  }

  .chip {
    display: inline-flex;
    align-items: center;
    gap: 8px;
    box-sizing: border-box;
    block-size: 100%;
    padding-inline: 14px 16px;
    border-radius: var(--radius-capsule);
    background: var(--home-object);
    box-shadow: var(--shadow-home-object);
    color: var(--color-text);
    cursor: default;
    transition: scale var(--motion-instant) var(--ease-press);
  }

  .chip:active {
    scale: 0.985;
  }

  .chip:focus-visible {
    outline: 2px solid var(--color-ring);
    outline-offset: 2px;
  }

  .glyph {
    display: inline-flex;
    flex: none;
    color: var(--color-muted);
  }

  .text {
    max-inline-size: 280px;
    overflow: hidden;
    font-size: var(--text-body);
    font-weight: 600;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .marks {
    display: inline-flex;
    flex: none;
    gap: 4px;
  }

  .quiet {
    flex: none;
    color: var(--color-muted);
    font-size: var(--text-label);
    white-space: nowrap;
  }

  .unsaved {
    flex: none;
    inline-size: 7px;
    block-size: 7px;
    border: 1.25px solid var(--color-faint);
    border-radius: var(--radius-capsule);
  }

  @media (prefers-reduced-motion: reduce) {
    .chip:active {
      scale: none;
    }
  }

  :global(:root[data-reduce-motion="true"]) .chip:active {
    scale: none;
  }
</style>
