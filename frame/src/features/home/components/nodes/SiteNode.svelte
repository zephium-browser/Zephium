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
  import { colourOf } from "../../lib/tint";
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
  let colour = $derived(image ? colourOf(image) : null);
  let failed = $derived(place.state === "failed");
  let key = $derived(`${item.search.id}/${place.id}`);
  // The site drawn small as it was read: its name over the first of its sections.
  let menu = $derived(place.rows.slice(0, 4).map((row) => row.label));
</script>

<div
  class="site"
  class:arrive={top.arrived(id)}
  style:inline-size={`${item.box.width}px`}
  style:block-size={`${item.box.height}px`}
  style:--sheet={`${SIZE.site.sheet}px`}
>
  <div
    class="main"
    role="button"
    tabindex="-1"
    aria-label={place.title}
    aria-pressed={top.selected(id)}
    aria-busy={place.state === "arriving"}
    aria-describedby={failed ? `${id}-why` : undefined}
    {@attach stop(id)}
  >
    <span class="frame" class:selected={top.selected(id)}>
      <Sheet
        picture={failed ? null : place.picture}
        width={SIZE.site.width}
        height={SIZE.site.sheet}
        host={place.host}
        {colour}
        dim={failed}
      >
        <span class="home" class:failed>
          {#if menu.length && !failed}
            <span class="nav">
              <Mark {image} name={place.title} host={place.host} size={10} />
              {#each menu as label, index (index)}<span class="link" dir="auto">{label}</span
                >{/each}
            </span>
          {/if}
          <span class="hero">
            <span class="plate"
              ><Mark {image} name={place.title} host={place.host} size={34} /></span
            >
            <span class="name" dir="auto">{place.title}</span>
          </span>
        </span>
      </Sheet>
    </span>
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
      </span>
    {/if}
  </div>
  {#if !far?.far}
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
    {#if item.social.length}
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

  .frame {
    display: block;
    border-radius: var(--home-sheet-radius);
  }

  /* With no picture, the site's own front drawn from what was read: its
     menu along the top and its name under its mark, in its colour. */
  .home {
    position: absolute;
    inset: 0;
    display: flex;
    flex-direction: column;
  }

  .nav {
    display: flex;
    align-items: center;
    gap: 9px;
    block-size: 24px;
    padding: 0 12px;
    overflow: hidden;
  }

  .link {
    flex: none;
    max-inline-size: 64px;
    overflow: hidden;
    color: var(--color-muted);
    font-size: 8px;
    font-weight: 500;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .hero {
    display: flex;
    flex: 1;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: 9px;
    min-block-size: 0;
    padding: 0 16px 12px;
  }

  .nav + .hero {
    padding-block-end: 24px;
  }

  .plate {
    display: grid;
    place-items: center;
    inline-size: 52px;
    block-size: 52px;
    border-radius: var(--radius-control);
    background: var(--home-object);
    box-shadow: var(--shadow-home-object);
  }

  .name {
    max-inline-size: 100%;
    overflow: hidden;
    color: var(--color-text);
    font-size: 15px;
    font-weight: 650;
    letter-spacing: -0.01em;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .failed {
    opacity: 0.55;
    filter: saturate(0.2);
  }

  .caption {
    display: flex;
    align-items: center;
    gap: 8px;
    block-size: 50px;
    padding: 0 2px;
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
    font-size: 13px;
    font-weight: 600;
    line-height: 17px;
  }

  .host {
    color: var(--color-faint);
    font-size: var(--text-label);
    line-height: 16px;
  }

  .open {
    position: absolute;
    inset-block-start: calc(var(--sheet) + 12px);
    inset-inline-end: 2px;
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
    padding-inline: 2px;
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
