<script lang="ts">
  import { getContext } from "svelte";
  import { canvasFar } from "$shared/canvas";
  import EngineMark from "$shared/ui/EngineMark";
  import { Shimmer } from "$shared/ui/presence";
  import * as m from "$shared/i18n/messages";
  import { homeTop, type HomeTop } from "../../lib/context";
  import { SIZE, namedPlaces, type HomeNode } from "../../lib/layout";
  import { nodeStop } from "../../lib/node";
  import Mark from "./Mark.svelte";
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
  // The results page as it was read: its first results, drawn small from what is known.
  let lines = $derived(
    [
      ...namedPlaces(search).map((place) => ({
        title: place.title,
        host: place.host,
        image: top.mark(place) ?? top.icon(place.icon),
      })),
      ...search.also.map((also) => ({
        title: also.title,
        host: also.host,
        image: top.icon(also.icon),
      })),
    ].slice(0, 3),
  );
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
  role="button"
  tabindex="-1"
  aria-label={m.home_results_of({ text: search.text })}
  aria-pressed={top.selected(id)}
  aria-busy={results.state === "reading"}
  style:inline-size={`${data.item.box.width}px`}
  style:block-size={`${data.item.box.height}px`}
  {@attach stop(id)}
>
  <span class="frame" class:selected={top.selected(id)}>
    <Sheet
      picture={results.picture}
      width={SIZE.results.width}
      height={SIZE.results.sheet}
      host=""
      colour="var(--home-paper)"
    >
      <span class="page">
        <span class="bar">
          {#if search.engine}<EngineMark engine={search.engine} size={10} />{/if}
          <span class="query" dir="auto">{search.text}</span>
        </span>
        {#if results.state === "read" || results.state === "unmapped"}
          {#each lines as line, index (index)}
            <span class="hit">
              <Mark image={line.image} name={line.title} host={line.host} size={10} />
              <span class="words">
                <span class="title" dir="auto">{line.title}</span>
                <span class="host" dir="auto">{line.host}</span>
              </span>
            </span>
          {/each}
        {/if}
      </span>
    </Sheet>
  </span>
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

  .frame {
    display: block;
    border-radius: var(--home-sheet-radius);
  }

  /* A results page drawn small from its own first results. */
  .page {
    display: flex;
    flex-direction: column;
    gap: 7px;
    padding: 10px 11px;
    color: var(--color-text);
  }

  .bar {
    display: flex;
    align-items: center;
    gap: 5px;
    block-size: 16px;
    padding: 0 7px;
    border-radius: var(--radius-capsule);
    background: var(--home-paper-field);
  }

  .query,
  .title,
  .host {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .query {
    font-size: 7.5px;
    font-weight: 500;
  }

  .hit {
    display: flex;
    align-items: center;
    gap: 6px;
    min-inline-size: 0;
  }

  .words {
    display: grid;
    min-inline-size: 0;
  }

  .title {
    font-size: 7.5px;
    font-weight: 600;
    line-height: 9px;
  }

  .host {
    color: var(--color-faint);
    font-size: 6.5px;
    line-height: 8px;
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
