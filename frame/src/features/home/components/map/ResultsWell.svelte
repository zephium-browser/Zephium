<script lang="ts">
  import { onMount } from "svelte";
  import type { MapSearch } from "$domain/home";
  import Button from "$shared/ui/Button";
  import EngineMark from "$shared/ui/EngineMark";
  import * as m from "$shared/i18n/messages";
  import type { EngineWell } from "../../lib/map/well.svelte";
  import { engineName } from "../../lib/map/words";
  import { MAP } from "../../lib/map/size";

  /**
   * The engine's own page, live inside the moment, where the engine asks the
   * person to choose. Native lays the page over the hole while all of it is
   * in view and nothing floats over it; anywhere else the hole stays calm.
   */
  let {
    search,
    well,
    onopen,
    onretry,
  }: {
    search: MapSearch;
    well: EngineWell | null;
    onopen: () => void;
    onretry: () => void;
  } = $props();
  const engine = $derived(engineName(search.engine));
  let hole = $state<HTMLElement>();
  const tab = $derived(well?.tab(search.id) ?? null);
  const shown = $derived(!!well?.shown(search.id));
  const refused = $derived(well?.refused === search.id);

  /** What stands over the desk: the field and its dock, the island, and anything open over them. */
  const OVER = '[role="combobox"][aria-expanded="true"], [popover]:popover-open, [role="dialog"]';
  const CHROME = "[data-desk-chrome], [data-desk-foot], .browser-sidebar";
  const DOCK = 56;
  const visible = (element: Element) =>
    element.getAttribute("data-open") !== "false" &&
    !element.closest("[inert]") &&
    element.getClientRects().length > 0;
  const clear = (box: DOMRect) => {
    for (const over of document.querySelectorAll(OVER)) if (visible(over)) return false;
    const canvas = hole?.closest(".work-canvas, .home-canvas")?.getBoundingClientRect();
    if (
      !canvas ||
      box.left < canvas.left ||
      box.right > canvas.right ||
      box.top < canvas.top ||
      box.bottom > canvas.bottom
    )
      return false;
    for (const chrome of document.querySelectorAll(CHROME)) {
      const at = chrome.getBoundingClientRect();
      const reach = chrome.hasAttribute("data-desk-field") ? DOCK : 0;
      if (
        at.width > 0 &&
        box.left < at.right &&
        box.right > at.left &&
        box.top < at.bottom + reach &&
        box.bottom > at.top
      )
        return false;
    }
    return true;
  };

  onMount(() => {
    let frame = 0;
    let placed = "";
    const id = search.id;
    const watch = () => {
      frame = requestAnimationFrame(watch);
      if (!well || !hole) return;
      const box = hole.getBoundingClientRect();
      const rect =
        box.width >= MAP.well.width / 3 && clear(box)
          ? {
              x: Math.round(box.left),
              y: Math.round(box.top),
              width: Math.round(box.width),
              height: Math.round(box.height),
            }
          : null;
      const key = rect ? `${rect.x},${rect.y},${rect.width},${rect.height}` : "";
      if (key === placed && rect) return;
      if (!rect && !placed) return;
      placed = key;
      well.place(id, rect);
    };
    frame = requestAnimationFrame(watch);
    return () => {
      cancelAnimationFrame(frame);
      well?.place(id, null);
    };
  });
</script>

<section class="well" aria-label={m.map_well_label({ engine })}>
  <header class="head" style:block-size={`${MAP.well.head}px`}>
    {#if search.engine}<EngineMark engine={search.engine} size={14} />{/if}
    <span class="hint">{m.map_well_hint({ engine })}</span>
    <Button variant="quiet" size="compact" onclick={onopen}>{m.map_well_open()}</Button>
  </header>
  <div class="hole" bind:this={hole} data-shown={shown || undefined}>
    {#if !shown}
      <div class="calm" role="status">
        {#if !tab || refused}
          <span>{m.map_well_missing({ engine })}</span>
          <Button
            variant="secondary"
            size="compact"
            onclick={() => {
              well?.again(search.id);
              onretry();
            }}>{m.map_well_show()}</Button
          >
        {:else}
          <span class="faint">{m.map_well_showing({ engine })}</span>
        {/if}
      </div>
    {/if}
  </div>
</section>

<style>
  .well {
    display: flex;
    flex-direction: column;
    box-sizing: border-box;
    inline-size: 100%;
    block-size: 100%;
    overflow: hidden;
    border-radius: var(--radius-card);
    background: var(--home-object);
    box-shadow: var(--shadow-home-object);
    pointer-events: auto;
  }

  .head {
    display: flex;
    flex: none;
    align-items: center;
    gap: 8px;
    padding-inline: 14px 6px;
    color: var(--color-muted);
    font-size: var(--text-label);
  }

  .hint {
    flex: 1;
    min-inline-size: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .hole {
    position: relative;
    flex: 1;
    margin: 0 6px 6px;
    overflow: hidden;
    border-radius: var(--radius-row);
    background: var(--color-fill);
  }

  .calm {
    position: absolute;
    inset: 0;
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: 12px;
    color: var(--color-muted);
    font-size: var(--text-label);
    text-align: center;
  }

  .faint {
    color: var(--color-faint);
  }
</style>
