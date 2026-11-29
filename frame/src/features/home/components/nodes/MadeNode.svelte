<script lang="ts">
  import { getContext } from "svelte";
  import { canvasFar } from "$shared/canvas";
  import { homeTop, type HomeTop } from "../../lib/context";
  import { AGENT, type HomeNode } from "../../lib/layout";
  import { nodeStop } from "../../lib/node";
  import { MADE_WORD } from "../../lib/agent";
  import MadeGlyph from "./MadeGlyph.svelte";

  let { id, data }: { id: string; data: { item: Extract<HomeNode, { kind: "made" }> } } = $props();
  const top = getContext<HomeTop>(homeTop);
  const stop = nodeStop();
  const far = getContext<{ far: boolean } | undefined>(canvasFar);
  let made = $derived(data.item.made);
  let word = $derived(MADE_WORD[made.kind]());
</script>

<!-- A thing the agent made: a small picture of it drawn from what it holds,
     opened full size over the desk like a page. -->
<div
  class="made"
  class:arrive={top.arrived(id)}
  role="button"
  tabindex="-1"
  aria-label={`${made.title || word}. ${word}`}
  aria-pressed={top.selected(id)}
  style:inline-size={`${data.item.box.width}px`}
  style:block-size={`${data.item.box.height}px`}
  {@attach stop(id)}
>
  <span
    class="sheet"
    class:selected={top.selected(id)}
    class:picks={made.kind === "picks"}
    style:block-size={`${AGENT.made.sheet}px`}
  >
    {#if made.withheld && !far?.far}
      <span class="summary" dir="auto">{made.summary || made.title}</span>
    {:else if top.made && !far?.far}
      {#await top.made()}
        <span class="blank"><MadeGlyph kind={made.kind} size={22} /></span>
      {:then { default: View }}
        <View {made} />
      {:catch}
        <span class="blank"><MadeGlyph kind={made.kind} size={22} /></span>
      {/await}
    {:else}<span class="blank"><MadeGlyph kind={made.kind} size={22} /></span>{/if}
  </span>
  {#if !far?.far}
    <span class="caption">
      <span class="title" dir="auto">{made.title || word}</span>
      <span class="kind"><MadeGlyph kind={made.kind} size={11} />{word}</span>
    </span>
  {/if}
</div>

<style>
  .made {
    display: flex;
    flex-direction: column;
    gap: 6px;
    cursor: default;
  }

  .sheet {
    position: relative;
    display: block;
    overflow: hidden;
    border-radius: var(--home-sheet-radius);
    background: var(--home-object);
    box-shadow: var(--shadow-home-object);
    isolation: isolate;
  }

  .summary {
    display: -webkit-box;
    overflow: hidden;
    padding: 12px;
    color: var(--color-label-secondary);
    font-size: var(--text-label);
    line-height: 17px;
    overflow-wrap: anywhere;
    -webkit-box-orient: vertical;
    -webkit-line-clamp: 5;
    line-clamp: 5;
  }

  .blank {
    position: absolute;
    inset: 0;
    display: grid;
    place-items: center;
    color: var(--color-faint);
  }

  .caption {
    display: flex;
    align-items: baseline;
    justify-content: space-between;
    gap: 10px;
    min-inline-size: 0;
    padding-inline: 2px;
  }

  .title {
    overflow: hidden;
    color: var(--color-label-secondary);
    font-size: var(--text-label);
    font-weight: 600;
    line-height: 16px;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .kind {
    display: inline-flex;
    flex: none;
    align-items: center;
    gap: 4px;
    color: var(--color-faint);
    font-size: var(--text-caption);
  }

  .sheet.selected:not(.picks) {
    box-shadow:
      0 0 0 2px var(--color-accent),
      var(--shadow-home-object);
  }

  .sheet.selected.picks {
    background: color-mix(in oklab, var(--color-agent-mark-deep) 12%, var(--home-object));
    box-shadow: var(--shadow-home-object);
  }
</style>
