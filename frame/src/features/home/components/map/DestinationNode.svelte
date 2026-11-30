<script lang="ts">
  import { getContext } from "svelte";
  import { ArrowRight01Icon, ArrowUpRight01Icon, PlayIcon } from "@hugeicons/core-free-icons";
  import { focusStop } from "$shared/canvas";
  import Icon from "$shared/ui/Icon";
  import IconButton from "$shared/ui/IconButton";
  import * as m from "$shared/i18n/messages";
  import type { MapSearch } from "$domain/home";
  import { homeTop, type HomeTop } from "../../lib/context";
  import type { MapHost } from "../../lib/map/host.svelte";
  import type { MapMoves } from "../../lib/map/keys";
  import { cardId, subsOf, type MapPiece } from "../../lib/map/layout";
  import { duration, glanceOf, kindOf, nodeFact, nodeName } from "../../lib/map/words";
  import Mark from "../nodes/Mark.svelte";
  import Wash from "./Wash.svelte";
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
  let tile = $derived(piece.form === "tile");
  let glance = $derived(glanceOf(destination));
  let kind = $derived(kindOf(destination));
  let video = $derived(kind === "video");
  let fact = $derived(nodeFact(destination));
  let length = $derived(
    video && tile ? glance?.facts.find((one) => one.kind === "duration") : undefined,
  );
  let image = $derived(top.icon(destination.icon));
  let broken = $state<string | null>(null);
  // Once visited, the page's own last frame stands for it rather than the cookieless picture.
  let visited = $derived(
    destination.opened
      ? (search.pages.find(
          (page) =>
            page.from?.kind === "destination" &&
            page.from.id === destination.id &&
            page.from.sub === null,
        )?.picture ?? null)
      : null,
  );
  let wanted = $derived(visited && visited !== broken ? visited : destination.picture);
  let picture = $derived(tile && near && wanted !== broken ? wanted : null);
  let loaded = $state<string | null>(null);
  let shownPicture = $derived(!!picture && loaded === picture);
  let opened = $derived(!!destination.opened);
  let open = $derived(!!destination.opened?.tab);
  let selected = $derived(host.selected.has(piece.stop));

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

{#snippet meta()}
  <span class="meta">
    {#if open}<span class="dot" aria-hidden="true"></span>
    {:else if opened}<span class="glyph" aria-hidden="true"
        ><Icon icon={ArrowUpRight01Icon} size={12} /></span
      >{/if}
    {#if tile}<Mark {image} name={destination.site} host={destination.host} size={14} />{/if}
    <span class="name" dir="auto">{destination.site}</span>
    {#if fact && !length}<span class="fact">{fact}</span>{/if}
  </span>
{/snippet}

{#if piece.expandable && !piece.expanded}<span class="stack" aria-hidden="true"></span>{/if}
<div
  class="destination"
  class:tile
  class:visited={opened}
  class:selected
  role="button"
  tabindex="-1"
  data-card-id={cardId(search.id, destination.id)}
  aria-label={nodeName(destination)}
  aria-pressed={selected || undefined}
  aria-busy={destination.glance === "reading" || undefined}
  style:inline-size={`${piece.box.width}px`}
  style:block-size={`${piece.box.height}px`}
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
  {#if tile}
    <span class="picture">
      <Wash colour={destination.colour} />
      {#if picture}
        <img
          src={picture}
          alt=""
          width={piece.box.width}
          height={116}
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
  {:else}
    <span class="mark"
      ><Mark {image} name={destination.site} host={destination.host} size={20} /></span
    >
  {/if}
  <span class="words">
    {#if tile}{@render meta()}<span class="title" dir="auto">{destination.title}</span>{:else}<span
        class="title"
        dir="auto">{destination.title}</span
      >{@render meta()}{/if}
  </span>
</div>
{#if piece.expandable && !piece.lead}
  <span class="chevron" class:open={piece.expanded}>
    <IconButton
      icon={ArrowRight01Icon}
      variant="glass"
      shape="circle"
      size={14}
      buttonSize={24}
      tabindex={-1}
      expanded={piece.expanded}
      label={piece.expanded
        ? m.map_hide_subpages({ site: destination.site })
        : m.map_show_subpages({ site: destination.site })}
      onclick={() => host.expand(search.id, destination.id)}
    />
  </span>
{/if}

<style>
  /* A row by default: the site's mark, its name and one fact, the title.
     Only a branch's lead with a real picture stands as a tile. */
  .destination {
    position: relative;
    display: flex;
    align-items: flex-start;
    gap: 10px;
    box-sizing: border-box;
    padding: 8px 10px;
    overflow: hidden;
    border-radius: var(--radius-card);
    background: var(--home-object);
    box-shadow: var(--shadow-home-object);
    color: var(--color-text);
    cursor: default;
    transition:
      translate var(--motion-fast) var(--ease-out),
      scale var(--motion-instant) var(--ease-press);
  }

  .destination.tile {
    flex-direction: column;
    gap: 0;
    padding: 0;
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
    inset-block-end: -4px;
    inset-inline: 10px;
    block-size: 24px;
    border-radius: var(--radius-card);
    background: var(--home-object);
    box-shadow: var(--shadow-home-object);
    opacity: 0.6;
    pointer-events: none;
  }

  .mark {
    display: flex;
    flex: none;
    margin-block-start: 2px;
  }

  .picture {
    position: relative;
    display: block;
    flex: none;
    inline-size: 100%;
    block-size: 116px;
    overflow: hidden;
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

  .words {
    display: flex;
    flex: 1;
    flex-direction: column;
    gap: 3px;
    min-inline-size: 0;
  }

  .tile .words {
    gap: 6px;
    padding: 9px 10px 8px;
  }

  .meta {
    display: flex;
    align-items: center;
    gap: 5px;
    min-inline-size: 0;
    color: var(--color-muted);
    font-size: var(--text-caption);
    font-weight: 500;
    line-height: 14px;
  }

  .name {
    flex: 0 1 auto;
    min-inline-size: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .fact {
    flex: none;
    margin-inline-start: auto;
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
    overflow: hidden;
    font-size: var(--text-label);
    font-weight: 600;
    line-height: 15px;
    -webkit-box-orient: vertical;
    -webkit-line-clamp: 2;
    line-clamp: 2;
  }

  .tile .title {
    font-size: var(--text-body);
    line-height: 17px;
  }

  .visited .title {
    color: var(--color-muted);
    font-weight: 500;
  }

  .chevron {
    position: absolute;
    inset-block-start: calc(50% - 12px);
    inset-inline-end: -12px;
    display: flex;
    opacity: 0;
    transition: opacity var(--motion-fast) var(--ease-out);
  }

  .chevron:focus-within,
  .chevron.open {
    opacity: 1;
  }

  .chevron.open :global(svg) {
    rotate: 180deg;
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
