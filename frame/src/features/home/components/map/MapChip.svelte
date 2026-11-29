<script lang="ts">
  import { getContext } from "svelte";
  import { focusStop } from "$shared/canvas";
  import EngineMark from "$shared/ui/EngineMark";
  import * as m from "$shared/i18n/messages";
  import { homeTop, type HomeTop } from "../../lib/context";
  import type { HomeNode } from "../../lib/layout";
  import { MAP } from "../../lib/map/size";
  import Mark from "../nodes/Mark.svelte";

  let { id, data }: { id: string; data: { item: Extract<HomeNode, { kind: "chip" }> } } = $props();
  const top = getContext<HomeTop>(homeTop);
  const at = focusStop();
  let search = $derived(data.item.search);
  let marks = $derived(search.destinations.slice(0, 3));
  let opened = $derived(search.destinations.filter((one) => one.opened).length);
  let stop = $derived(`s:${search.id}`);

  function keys(event: KeyboardEvent) {
    if (event.key === " ") event.preventDefault();
    if (event.key !== "Delete" && event.key !== "Backspace") return;
    event.preventDefault();
    event.stopPropagation();
    top.intent({ kind: "forget", search: search.id });
  }
</script>

<div class="chip-row" style:block-size={`${MAP.chip.height}px`}>
  <div
    role="button"
    tabindex="-1"
    class="chip"
    class:arrive={top.arrived(id)}
    aria-expanded="false"
    aria-label={m.map_chip_name({ text: search.text })}
    style:max-inline-size={`${MAP.chip.maxWidth}px`}
    {@attach at(stop)}
    onclick={() => top.activate(stop)}
    onkeydown={keys}
    onkeyup={(event) => {
      if (event.key === " ") top.activate(stop);
    }}
  >
    {#if search.engine}<EngineMark engine={search.engine} size={14} />{/if}
    <span class="text" dir="auto">{search.text}</span>
    {#if marks.length}
      <span class="marks" aria-hidden="true">
        {#each marks as one (one.id)}<Mark
            image={top.icon(one.icon)}
            name={one.site}
            host={one.host}
            size={16}
          />{/each}
      </span>
    {/if}
    {#if opened}<span class="opened">· {m.map_opened_count({ count: opened })}</span>{/if}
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

  .opened {
    flex: none;
    color: var(--color-muted);
    font-size: var(--text-label);
    white-space: nowrap;
  }

  @media (prefers-reduced-motion: reduce) {
    .chip:active {
      scale: none;
    }
  }
</style>
