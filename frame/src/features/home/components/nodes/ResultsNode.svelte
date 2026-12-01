<script lang="ts">
  import { getContext } from "svelte";
  import { canvasFar } from "$shared/canvas";
  import EngineMark from "$shared/ui/EngineMark";
  import { Shimmer } from "$shared/ui/presence";
  import * as m from "$shared/i18n/messages";
  import { homeTop, type HomeTop } from "../../lib/context";
  import { SIZE, namedPlaces, type HomeNode } from "../../lib/layout";
  import { nodeStop } from "../../lib/node";
  import Sheet from "./Sheet.svelte";

  let { id, data }: { id: string; data: { item: Extract<HomeNode, { kind: "results" }> } } =
    $props();
  const top = getContext<HomeTop>(homeTop);
  const stop = nodeStop();
  const far = getContext<{ far: boolean } | undefined>(canvasFar);
  let search = $derived(data.item.search);
  let results = $derived(data.item.results);
  const ENGINE: Record<string, string> = {
    google: "Google",
    duckduckgo: "DuckDuckGo",
    bing: "Bing",
    brave: "Brave",
  };
  let engine = $derived(search.engine ? ENGINE[search.engine] : undefined);
  let total = $derived(namedPlaces(search).length + search.also.length + results.organic);
  let caption = $derived(
    results.state === "reading"
      ? m.home_results_reading()
      : results.state === "failed"
        ? m.home_results_failed()
        : engine
          ? m.home_results_on({ engine })
          : m.home_results(),
  );
</script>

<div
  class="results"
  class:arrive={top.arrived(id)}
  class:row={!results.picture}
  class:selected={!results.picture && top.selected(id)}
  class:far={far?.far}
  role="button"
  tabindex="-1"
  aria-label={m.home_results_of({ text: search.text })}
  aria-pressed={top.selected(id)}
  aria-busy={results.state === "reading"}
  style:inline-size={`${data.item.box.width}px`}
  style:block-size={`${data.item.box.height}px`}
  {@attach stop(id)}
>
  {#if results.picture}
    <span class="frame" class:selected={top.selected(id)}>
      <Sheet picture={results.picture} width={SIZE.results.width} height={SIZE.results.sheet}>
        <span class="blank"
          >{#if search.engine}<EngineMark engine={search.engine} size={22} />{/if}</span
        >
      </Sheet>
    </span>
  {:else if search.engine}
    <EngineMark engine={search.engine} size={far?.far ? 26 : 16} />
  {/if}
  {#if !far?.far}
    <span class="caption">
      {#if results.state === "reading"}<Shimmer text={caption} />{:else}<span class="name"
          >{caption}</span
        >{#if results.state === "read" && total > 0}<span class="count"
            >{m.home_results_count({ count: total })}</span
          >{/if}{/if}
    </span>
  {/if}
</div>

<style>
  .results {
    display: flex;
    flex-direction: column;
    gap: 8px;
    cursor: default;
  }

  /* With no picture of the page, the way to all the results is a line of
     words on the ground. */
  .row {
    box-sizing: border-box;
    flex-direction: row;
    align-items: center;
    gap: 8px;
    padding: 0 10px;
    border-radius: var(--home-row-radius);
  }

  .row:hover {
    background: var(--home-object-soft);
  }

  .row.far {
    justify-content: center;
  }

  .frame {
    display: block;
    border-radius: var(--home-sheet-radius);
  }

  .blank {
    position: absolute;
    inset: 0;
    display: grid;
    place-items: center;
  }

  .caption {
    display: flex;
    align-items: baseline;
    gap: 6px;
    min-inline-size: 0;
    padding-inline: 2px;
    color: var(--color-muted);
    font-size: var(--text-label);
    line-height: 16px;
    white-space: nowrap;
  }

  .name {
    color: var(--color-label-secondary);
    font-weight: 550;
  }

  .count {
    color: var(--color-faint);
  }
</style>
