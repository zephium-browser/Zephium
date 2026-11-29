<script lang="ts">
  import KeyHint from "$shared/ui/KeyHint";
  import { IS_MAC } from "$shared/platform";
  import * as m from "$shared/i18n/messages";
  import type { IconRef } from "$shared/ipc/bindings";
  import type { Destination, MapSearch } from "$domain/home";
  import type { MapHost } from "../../lib/map/host.svelte";
  import { subsOf } from "../../lib/map/layout";
  import { LEAD_SUBS, MAP } from "../../lib/map/size";
  import { day, factRow, glanceOf } from "../../lib/map/words";
  import Mark from "../nodes/Mark.svelte";
  import Plate from "./Plate.svelte";

  let {
    host,
    search,
    destination,
    x,
    y,
    side,
    maxHeight = MAP.card.maxHeight,
    icon,
    onheight,
  }: {
    host: MapHost;
    search: MapSearch;
    destination: Destination;
    x: number;
    y: number;
    /** The side of the node it stands on, so it grows from there. */
    side: "right" | "left";
    /** The most the room lets it grow to. */
    maxHeight?: number;
    icon: (ref: IconRef | null) => ImageData | null;
    onheight?: (height: number) => void;
  } = $props();
  let glance = $derived(glanceOf(destination));
  let failed = $derived(typeof destination.glance === "object" && "failed" in destination.glance);
  let text = $derived(glance?.text ?? (failed || !glance ? destination.snippet : null));
  let fromResults = $derived(!glance?.text && !!destination.snippet);
  let published = $derived(
    glance?.published ??
      glance?.facts.flatMap((one) =>
        one.kind === "date" && one.which === "published" ? [one.date] : [],
      )[0] ??
      null,
  );
  let facts = $derived(
    (glance?.facts ?? [])
      .filter(
        (one) => !(one.kind === "date" && one.which === "published" && one.date === published),
      )
      .slice(0, 6)
      .map(factRow),
  );
  let author = $derived(
    glance?.author && !glance.facts.some((one) => one.kind === "author") ? glance.author : null,
  );
  let lead = $derived(destination.id === search.lead);
  let subs = $derived(subsOf(search, destination));
  let listed = $derived(lead ? subs.slice(LEAD_SUBS) : subs.slice(0, 4));
  let broken = $state<string | null>(null);
  // The picture is the card's head only where the page has one; else the title leads.
  let picture = $derived(
    [destination.card, destination.picture].find((one) => one && one !== broken) ?? null,
  );
  let loaded = $state<string | null>(null);
  let image = $derived(icon(destination.icon));
  let height = $state(0);
  $effect(() => onheight?.(height));
  const command = IS_MAC ? "⌘" : "Ctrl";
</script>

<div
  class="card"
  class:left={side === "left"}
  role="group"
  aria-label={m.map_card_name({ title: destination.title })}
  style:left={`${x}px`}
  style:top={`${y}px`}
  style:inline-size={`${MAP.card.width}px`}
  style:max-block-size={`${maxHeight}px`}
  bind:offsetHeight={height}
  onpointerenter={() => host.onCard(true)}
  onpointerleave={() => host.onCard(false)}
>
  {#if picture}<span class="picture">
      <Plate
        {image}
        name={destination.site}
        host={destination.host}
        colour={destination.colour}
        mark={32}
      />
      <img
        src={picture}
        alt=""
        width="296"
        height="166"
        decoding="async"
        draggable="false"
        class:shown={loaded === picture}
        onload={() => (loaded = picture)}
        onerror={() => (broken = picture)}
      />
    </span>{/if}
  <p class="title" dir="auto">{glance?.title ?? destination.title}</p>
  <p class="site">
    <Mark {image} name={destination.site} host={destination.host} size={14} />
    <span class="name" dir="auto">{glance?.site ?? destination.site}</span>
    {#if published}<span class="date">· {day(published)}</span>{/if}
  </p>
  {#if text}
    <p class="text" dir="auto">{text}</p>
    {#if fromResults}<p class="caption">{m.map_from_results()}</p>{/if}
  {/if}
  {#if facts.length || author}
    <dl class="facts">
      {#if author}<div>
          <dt>{m.map_fact_author()}</dt>
          <dd dir="auto">{author}</dd>
        </div>{/if}
      {#each facts as fact, n (n)}<div>
          <dt>{fact.label}</dt>
          <dd dir="auto">{fact.value}</dd>
        </div>{/each}
    </dl>
  {/if}
  {#if listed.length}
    <ul class="subs">
      {#each listed as sub (sub.id)}
        <li>
          <button
            type="button"
            class="sub"
            tabindex="-1"
            onclick={(event) => host.openSub(search.id, sub, event.metaKey || event.ctrlKey)}
          >
            <span class="label" dir="auto">{sub.label}</span>
            {#if sub.host}<span class="host" dir="auto">{sub.host}</span>{/if}
          </button>
        </li>
      {/each}
    </ul>
  {/if}
  <div class="actions">
    <button
      type="button"
      class="primary"
      tabindex="-1"
      onclick={(event) => host.open(search.id, destination.id, event.metaKey || event.ctrlKey)}
      >{m.map_open()}<KeyHint keys={["↩"]} /></button
    >
    <button type="button" tabindex="-1" onclick={() => host.toggleLook(search.id, destination.id)}
      >{m.map_quick_look()}<KeyHint keys={["Space"]} /></button
    >
    <button type="button" tabindex="-1" onclick={() => host.keep(search.id, destination.id)}
      >{m.map_add_to_desk()}<KeyHint keys={["A"]} /></button
    >
    {#if host.canAsk()}<button
        type="button"
        tabindex="-1"
        onclick={() => host.ask(search.id, destination.id)}
        >{m.map_ask()}<KeyHint keys={[command, "↩"]} /></button
      >{/if}
  </div>
</div>

<style>
  .card {
    position: absolute;
    z-index: 4;
    display: flex;
    flex-direction: column;
    box-sizing: border-box;
    padding: 12px;
    overflow: hidden;
    border-radius: var(--radius-card);
    background: var(--sidebar-card);
    box-shadow: var(--shadow-panel);
    color: var(--color-text);
    pointer-events: auto;
    transform-origin: left top;
    animation: card-in var(--motion-fast) var(--ease-out);
  }

  .card.left {
    transform-origin: right top;
  }

  p {
    margin: 0;
  }

  .picture {
    position: relative;
    display: block;
    flex: none;
    inline-size: 296px;
    block-size: 166px;
    overflow: hidden;
    border-radius: var(--radius-row);
  }

  img {
    position: absolute;
    inset: 0;
    inline-size: 100%;
    block-size: 100%;
    object-fit: cover;
    opacity: 0;
    transition: opacity var(--motion-base) var(--ease-out);
  }

  img.shown {
    opacity: 1;
  }

  .title {
    display: -webkit-box;
    overflow: hidden;
    font-size: var(--text-card-title);
    font-weight: 600;
    line-height: 20px;
    -webkit-box-orient: vertical;
    -webkit-line-clamp: 3;
    line-clamp: 3;
  }

  .picture + .title {
    margin-block-start: 12px;
  }

  .site {
    display: flex;
    align-items: center;
    gap: 6px;
    margin-block-start: 6px;
    color: var(--color-muted);
    font-size: var(--text-label);
    line-height: 16px;
  }

  .name {
    min-inline-size: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .date {
    flex: none;
  }

  .text {
    display: -webkit-box;
    margin-block-start: 8px;
    overflow: hidden;
    font-size: var(--text-body);
    line-height: 19px;
    -webkit-box-orient: vertical;
    -webkit-line-clamp: 3;
    line-clamp: 3;
  }

  .caption {
    margin-block-start: 4px;
    color: var(--color-faint);
    font-size: var(--text-caption);
    line-height: 14px;
  }

  .facts {
    display: grid;
    grid-template-columns: 1fr 1fr;
    gap: 8px 12px;
    margin: 10px 0 0;
  }

  .facts div {
    min-inline-size: 0;
  }

  dt {
    color: var(--color-faint);
    font-size: var(--text-caption);
    line-height: 14px;
  }

  dd {
    margin: 0;
    overflow: hidden;
    font-size: var(--text-label);
    font-weight: 600;
    font-variant-numeric: tabular-nums;
    line-height: 16px;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .subs {
    flex: 0 1 auto;
    min-block-size: 0;
    margin: 10px -4px 0;
    padding: 0;
    overflow: auto;
    list-style: none;
  }

  .sub {
    display: flex;
    align-items: center;
    gap: 8px;
    inline-size: 100%;
    block-size: 28px;
    padding-inline: 4px;
    border: 0;
    border-radius: var(--radius-inset);
    background: transparent;
    color: var(--color-text);
    font: inherit;
    font-size: var(--text-label);
    text-align: start;
    cursor: default;
  }

  .sub:hover {
    background: var(--color-fill);
  }

  .label {
    flex: 1;
    min-inline-size: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .host {
    flex: none;
    color: var(--color-faint);
    font-size: var(--text-caption);
  }

  .actions {
    display: flex;
    flex: none;
    flex-wrap: wrap;
    gap: 4px;
    margin-block-start: 12px;
  }

  .actions button {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    block-size: 32px;
    padding-inline: 10px 6px;
    border: 0;
    border-radius: var(--radius-control-compact);
    background: var(--color-fill);
    color: var(--color-text);
    font: inherit;
    font-size: var(--text-label);
    cursor: default;
  }

  .actions button:hover {
    background: var(--color-fill-hover);
  }

  .actions .primary {
    background: var(--color-accent);
    color: var(--color-on-accent);
  }

  .actions .primary:hover {
    background: var(--color-accent-hover);
  }

  @keyframes card-in {
    from {
      opacity: 0;
      scale: 0.98;
    }
  }

  @media (prefers-reduced-motion: reduce) {
    .card {
      animation-name: card-fade;
    }
  }

  :global(:root[data-reduce-motion="true"]) .card {
    animation-name: card-fade;
  }

  @keyframes card-fade {
    from {
      opacity: 0;
    }
  }
</style>
