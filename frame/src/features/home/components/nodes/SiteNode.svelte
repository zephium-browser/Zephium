<script lang="ts">
  import { getContext } from "svelte";
  import { canvasFar, focusStop } from "$shared/canvas";
  import Icon from "$shared/ui/Icon";
  import { Shimmer } from "$shared/ui/presence";
  import * as m from "$shared/i18n/messages";
  import { homeTop, type HomeTop } from "../../lib/context";
  import { SIZE, type HomeNode } from "../../lib/layout";
  import { NETWORK_MARK, NETWORK_NAME } from "../../lib/marks";
  import { nodeStop } from "../../lib/node";
  import { refusal } from "../../lib/refusal";
  import Mark from "./Mark.svelte";
  import Sheet from "./Sheet.svelte";

  let { id, data }: { id: string; data: { item: Extract<HomeNode, { kind: "site" }> } } = $props();
  const top = getContext<HomeTop>(homeTop);
  const stop = nodeStop();
  const at = focusStop();
  const far = getContext<{ far: boolean } | undefined>(canvasFar);
  let item = $derived(data.item);
  let place = $derived(item.place);
  let image = $derived(top.mark(place) ?? top.icon(place.icon));
  let failed = $derived(place.state === "failed");
  let key = $derived(`${item.search.id}/${place.id}`);
  // A site is drawn by its own picture, or by its name: never by a page made up for it.
  let pictured = $derived(!!place.picture && !failed);
</script>

<div
  class="site"
  class:arrive={top.arrived(id)}
  style:inline-size={`${item.box.width}px`}
  style:block-size={`${item.box.height}px`}
>
  <div
    class="main"
    class:row={!pictured}
    class:selected={!pictured && top.selected(id)}
    class:far={far?.far}
    role="button"
    tabindex="-1"
    aria-label={place.title}
    aria-pressed={top.selected(id)}
    aria-busy={place.state === "arriving"}
    aria-describedby={failed ? `${id}-why` : undefined}
    style:block-size={pictured ? undefined : `${SIZE.site.row}px`}
    {@attach stop(id)}
  >
    {#if pictured}
      <span class="frame" class:selected={top.selected(id)}>
        <Sheet
          picture={place.picture}
          width={SIZE.site.width}
          height={SIZE.site.sheet}
        >
          <span class="blank"><Mark {image} name={place.title} host={place.host} size={30} /></span>
        </Sheet>
      </span>
    {:else}
      <span class="mark" class:failed
        ><Mark {image} name={place.title} host={place.host} size={far?.far ? 34 : 26} /></span
      >
    {/if}
    {#if !far?.far}
      <span class="caption">
        <span class="words">
          <span class="title" dir="auto">{place.title}</span>
          {#if place.state === "arriving"}
            <span class="host"><Shimmer text={m.home_reading_site({ host: place.host })} /></span>
          {:else if failed}
            <span class="host">{m.home_site_unread()}</span>
            <span class="why" id={`${id}-why`}>{refusal(place.failure ?? "unreadable")}</span>
          {:else}
            <span class="host" dir="auto">{place.host}</span>
          {/if}
        </span>
        {#if failed}
          <button
            type="button"
            class="open"
            tabindex="-1"
            onclick={(event) => {
              event.stopPropagation();
              top.intent({ kind: "site", search: item.search.id, place: place.id });
            }}>{m.home_open_site()}</button
          >
        {/if}
      </span>
    {/if}
  </div>
  {#if !far?.far && item.social.length}
    <span class="social">
      {#each item.social as network (network)}
        <button
          type="button"
          class="network"
          aria-label={NETWORK_NAME[network]}
          title={NETWORK_NAME[network]}
          {@attach at(`e:${key}/${network}`)}
          onclick={(event) => {
            event.stopPropagation();
            top.intent({ kind: "social", search: item.search.id, place: place.id, network });
          }}><Icon icon={NETWORK_MARK[network]} size={15} /></button
        >
      {/each}
    </span>
  {/if}
</div>

<style>
  .site {
    position: relative;
    display: flex;
    flex-direction: column;
  }

  .main {
    display: flex;
    flex-direction: column;
    border-radius: var(--home-sheet-radius);
    cursor: default;
  }

  /* With no picture of it, the site is its mark and its name on one small
     object: the one thing in a search that stands above the ground. */
  .row {
    box-sizing: border-box;
    flex-direction: row;
    align-items: center;
    gap: 12px;
    padding: 0 12px 0 14px;
    border-radius: var(--home-node-radius);
    background: var(--home-object);
    box-shadow: var(--shadow-home-object);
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

  .mark {
    display: grid;
    flex: none;
    place-items: center;
  }

  .failed {
    opacity: 0.55;
    filter: saturate(0.2);
  }

  .caption {
    display: flex;
    flex: 1;
    align-items: center;
    gap: 8px;
    min-inline-size: 0;
    block-size: 50px;
    padding: 0 2px;
  }

  .row .caption {
    padding: 0;
  }

  .words {
    display: grid;
    flex: 1;
    gap: 1px;
    min-inline-size: 0;
  }

  .title,
  .host {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .title {
    color: var(--color-text);
    font-size: 14px;
    font-weight: 600;
    letter-spacing: -0.005em;
    line-height: 18px;
  }

  .host {
    color: var(--color-faint);
    font-size: var(--text-label);
    line-height: 16px;
  }

  .open {
    flex: none;
    block-size: 26px;
    padding: 0 10px;
    border: 0;
    border-radius: var(--radius-control-compact);
    background: var(--color-fill);
    color: var(--color-text);
    font: inherit;
    font-size: var(--text-label);
    cursor: default;
  }

  .open:hover {
    background: var(--color-fill-hover);
  }

  .why {
    position: absolute;
    inline-size: 1px;
    block-size: 1px;
    overflow: hidden;
    clip-path: inset(50%);
    white-space: nowrap;
  }

  .social {
    display: flex;
    gap: 2px;
    block-size: 34px;
    padding-inline: 8px;
    align-items: flex-end;
  }

  .network {
    display: grid;
    place-items: center;
    inline-size: 28px;
    block-size: 28px;
    padding: 0;
    border: 0;
    border-radius: var(--radius-control-compact);
    background: transparent;
    color: var(--color-muted);
    cursor: default;
  }

  .network:hover {
    background: var(--color-fill);
    color: var(--color-text);
  }
</style>
