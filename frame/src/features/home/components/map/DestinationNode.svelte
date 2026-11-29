<script lang="ts">
  import { getContext } from "svelte";
  import { ArrowRight01Icon, ArrowUpRight01Icon, PlayIcon } from "@hugeicons/core-free-icons";
  import { focusStop } from "$shared/canvas";
  import Icon from "$shared/ui/Icon";
  import * as m from "$shared/i18n/messages";
  import type { MapSearch } from "$domain/home";
  import { homeTop, type HomeTop } from "../../lib/context";
  import type { MapHost } from "../../lib/map/host.svelte";
  import type { MapMoves } from "../../lib/map/keys";
  import { cardId, subsOf, type MapPiece } from "../../lib/map/layout";
  import { MAP } from "../../lib/map/size";
  import { duration, glanceOf, kindOf, nodeFact, nodeName } from "../../lib/map/words";
  import Mark from "../nodes/Mark.svelte";
  import Plate from "./Plate.svelte";
  import { mapKey } from "../../lib/map/keyboard";

  let {
    search,
    piece,
    moves,
    near,
    host,
  }: {
    search: MapSearch;
    piece: Extract<MapPiece, { kind: "destination" }>;
    moves: MapMoves;
    /** Near the view: its picture is drawn; far, it is let go. */
    near: boolean;
    host: MapHost;
  } = $props();
  const top = getContext<HomeTop>(homeTop);
  const at = focusStop();
  let destination = $derived(piece.destination);
  let lead = $derived(piece.lead);
  let size = $derived(lead ? MAP.lead : MAP.node);
  let glance = $derived(glanceOf(destination));
  let kind = $derived(kindOf(destination));
  let video = $derived(kind === "video");
  let fact = $derived(nodeFact(destination));
  let length = $derived(video ? glance?.facts.find((one) => one.kind === "duration") : undefined);
  let image = $derived(top.icon(destination.icon));
  let broken = $state<string | null>(null);
  let picture = $derived(near && destination.picture !== broken ? destination.picture : null);
  let loaded = $state<string | null>(null);
  let shownPicture = $derived(!!picture && loaded === picture);
  let opened = $derived(!!destination.opened);
  let open = $derived(!!destination.opened?.tab);
  let selected = $derived(host.selected.has(piece.stop));
  let text = $derived(lead ? (glance?.text ?? destination.snippet) : null);

  function click(event: MouseEvent) {
    if (event.shiftKey) {
      if (selected) host.selected.delete(piece.stop);
      else host.select(piece.stop, search.id);
      return;
    }
    host.open(search.id, destination.id, event.metaKey || event.ctrlKey);
  }
  const keys = (event: KeyboardEvent) =>
    mapKey(event, {
      host,
      search: search.id,
      stop: piece.stop,
      moves,
      destination: destination.id,
      expandable: piece.expandable && !piece.expanded,
      firstSub: piece.expandable
        ? `u:${search.id}/${destination.id}/${subsOf(search, destination)[0]?.id}`
        : null,
    });
  const keyed = (event: FocusEvent) =>
    (event.currentTarget as HTMLElement).matches(":focus-visible");
</script>

{#if piece.expandable && !piece.expanded && !lead}<span class="stack" aria-hidden="true"
  ></span>{/if}
<div
  class="destination"
  class:lead
  class:visited={opened}
  class:selected
  class:pictured={!!shownPicture}
  role="button"
  tabindex="-1"
  data-card-id={cardId(search.id, destination.id)}
  aria-label={nodeName(destination)}
  aria-pressed={selected || undefined}
  aria-busy={destination.glance === "reading" || undefined}
  style:inline-size={`${size.width}px`}
  style:block-size={`${size.height}px`}
  {@attach at(piece.stop)}
  onclick={click}
  onkeydown={keys}
  onpointerenter={() => host.enter(search.id, destination.id)}
  onpointerleave={(event) =>
    host.leave(search.id, destination.id, { x: event.clientX, y: event.clientY })}
  onfocus={(event) => {
    if (keyed(event)) host.enter(search.id, destination.id);
  }}
  onblur={() => host.leave(search.id, destination.id)}
>
  <span
    class="picture"
    style:inline-size={`${size.picture.width}px`}
    style:block-size={`${size.picture.height}px`}
  >
    <Plate
      {image}
      name={destination.site}
      host={destination.host}
      colour={destination.colour}
      mark={lead ? 32 : 24}
    />
    {#if picture}
      <img
        src={picture}
        alt=""
        width={size.picture.width}
        height={size.picture.height}
        decoding="async"
        draggable="false"
        class:shown={shownPicture}
        onload={() => (loaded = picture)}
        onerror={() => (broken = picture)}
      />
    {/if}
    {#if video && shownPicture}
      <span class="disc" aria-hidden="true"><Icon icon={PlayIcon} size={14} /></span>
      {#if length}<span class="chip">{duration(length.seconds)}</span>{/if}
    {/if}
  </span>
  <span class="site">
    {#if open}<span class="dot" aria-hidden="true"></span>
    {:else if opened}<span class="glyph" aria-hidden="true"
        ><Icon icon={ArrowUpRight01Icon} size={12} /></span
      >{/if}
    <Mark {image} name={destination.site} host={destination.host} size={14} />
    <span class="name" dir="auto">{destination.site}</span>
    {#if fact}<span class="fact">{fact}</span>{/if}
  </span>
  <span class="title" dir="auto">{destination.title}</span>
  {#if text}<span class="text" dir="auto">{text}</span>{/if}
</div>
{#if piece.expandable && !lead}
  <button
    type="button"
    class="chevron"
    class:open={piece.expanded}
    tabindex="-1"
    aria-expanded={piece.expanded}
    aria-label={piece.expanded
      ? m.map_hide_subpages({ site: destination.site })
      : m.map_show_subpages({ site: destination.site })}
    onclick={() => host.expand(search.id, destination.id)}
    ><Icon icon={ArrowRight01Icon} size={14} /></button
  >
{/if}

<style>
  /* Calm by default: a small plate, the site, the title. A real picture is
     the hero only where the page has one; otherwise its site's own plate. */
  .destination {
    position: relative;
    display: flex;
    flex-direction: column;
    box-sizing: border-box;
    padding: 6px 6px 0;
    border-radius: var(--radius-card);
    background: var(--home-object);
    box-shadow: var(--shadow-home-object);
    color: var(--color-text);
    cursor: default;
    transition:
      translate var(--motion-fast) var(--ease-out),
      scale var(--motion-instant) var(--ease-press);
  }

  .destination:hover {
    translate: 0 -2px;
  }

  .destination:active {
    scale: 0.985;
  }

  .destination:focus-visible {
    outline: 2px solid var(--color-ring);
    outline-offset: 2px;
  }

  .destination.selected::after {
    position: absolute;
    inset: 0;
    border-radius: inherit;
    background: var(--row-active);
    content: "";
    pointer-events: none;
  }

  /* More pages of the same site wait under it, as a page stack. */
  .stack {
    position: absolute;
    inset-block-end: -5px;
    inset-inline: 10px;
    block-size: 32px;
    border-radius: var(--radius-card);
    background: var(--home-object);
    box-shadow: var(--shadow-home-object);
    opacity: 0.6;
    pointer-events: none;
  }

  .picture {
    position: relative;
    display: block;
    flex: none;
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

  .disc {
    position: absolute;
    inset-block-start: 50%;
    inset-inline-start: 50%;
    display: grid;
    place-items: center;
    inline-size: 32px;
    block-size: 32px;
    margin: -16px 0 0 -16px;
    border-radius: 50%;
    background: color-mix(in oklab, var(--color-float) 92%, transparent);
    color: var(--color-text);
  }

  .chip {
    position: absolute;
    inset-block-end: 6px;
    inset-inline-end: 6px;
    padding: 1px 6px;
    border-radius: var(--radius-inset);
    background: var(--color-float);
    color: var(--color-text);
    font-size: var(--text-caption);
    font-weight: 600;
    font-variant-numeric: tabular-nums;
    line-height: 16px;
  }

  .site {
    display: flex;
    align-items: center;
    gap: 5px;
    block-size: 14px;
    margin-block-start: 10px;
    padding-inline: 4px;
    color: var(--color-muted);
    font-size: var(--text-caption);
    font-weight: 500;
    line-height: 14px;
  }

  .name {
    flex: 1;
    min-inline-size: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .fact {
    flex: none;
    color: var(--color-text);
    font-weight: 600;
    font-variant-numeric: tabular-nums;
  }

  .dot {
    flex: none;
    inline-size: 6px;
    block-size: 6px;
    border-radius: 50%;
    background: var(--color-text);
  }

  .glyph {
    display: flex;
    flex: none;
    color: var(--color-faint);
  }

  .title {
    display: -webkit-box;
    margin-block-start: 6px;
    padding-inline: 4px;
    overflow: hidden;
    font-size: var(--text-body);
    font-weight: 600;
    line-height: 16px;
    -webkit-box-orient: vertical;
    -webkit-line-clamp: 2;
    line-clamp: 2;
  }

  .visited .title {
    color: var(--color-muted);
    font-weight: 500;
  }

  .lead .title {
    font-size: var(--text-card-title);
    line-height: 20px;
  }

  .text {
    display: -webkit-box;
    margin-block-start: 4px;
    padding-inline: 4px;
    overflow: hidden;
    color: var(--color-muted);
    font-size: var(--text-label);
    line-height: 17px;
    -webkit-box-orient: vertical;
    -webkit-line-clamp: 2;
    line-clamp: 2;
  }

  .chevron {
    position: absolute;
    inset-block-start: calc(50% - 12px);
    inset-inline-end: -12px;
    display: grid;
    place-items: center;
    inline-size: 24px;
    block-size: 24px;
    padding: 0;
    border: 0;
    border-radius: 50%;
    background: var(--home-object);
    box-shadow: var(--shadow-home-object);
    color: var(--color-muted);
    opacity: 0;
    transition: opacity var(--motion-fast) var(--ease-out);
  }

  .chevron:hover {
    color: var(--color-text);
  }

  .chevron:focus-visible {
    outline: 2px solid var(--color-ring);
    outline-offset: 2px;
    opacity: 1;
  }

  .chevron.open {
    rotate: 180deg;
    opacity: 1;
  }

  :global(.map-piece:hover) .chevron,
  :global(.map-piece:focus-within) .chevron {
    opacity: 1;
  }

  @media (prefers-reduced-motion: reduce) {
    .destination,
    img,
    .chevron {
      transition: opacity var(--motion-fast) linear;
    }

    .destination:hover {
      translate: none;
    }

    .destination:active {
      scale: none;
    }
  }

  :global(:root[data-reduce-motion="true"]) .destination:hover {
    translate: none;
  }

  :global(:root[data-reduce-motion="true"]) .destination:active {
    scale: none;
  }
</style>
