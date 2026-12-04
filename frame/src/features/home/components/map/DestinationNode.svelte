<script lang="ts">
  import { getContext } from "svelte";
  import { ArrowRight01Icon, PlayIcon } from "@hugeicons/core-free-icons";
  import { focusStop } from "$shared/canvas";
  import Icon from "$shared/ui/Icon";
  import IconButton from "$shared/ui/IconButton";
  import * as m from "$shared/i18n/messages";
  import type { MapSearch } from "$domain/home";
  import { homeTop, type HomeTop } from "../../lib/context";
  import type { MapHost } from "../../lib/map/host.svelte";
  import type { MapMoves } from "../../lib/map/keys";
  import type { MapPiece, Social } from "../../lib/map/layout";
  import { cardId, subsOf } from "../../lib/map/subs";
  import { NETWORK_MARK, NETWORK_NAME } from "../../lib/marks";
  import { MAP } from "../../lib/map/size";
  import { cardText, duration, glanceOf, kindOf, nodeFact, nodeName } from "../../lib/map/words";
  import Mark from "../nodes/Mark.svelte";
  import { mapKey } from "../../lib/map/keyboard";

  let {
    search,
    piece,
    moves,
    near,
    host,
    social = [],
    movesOf,
  }: {
    search: MapSearch;
    piece: Extract<MapPiece, { kind: "destination" }>;
    moves: MapMoves;
    /** The named site's profiles, along the foot of its card. */
    social?: readonly Social[];
    movesOf?: (stop: string) => MapMoves;
    /** Near the view: its picture is drawn; far, it is let go. */
    near: boolean;
    host: MapHost;
  } = $props();
  const top = getContext<HomeTop>(homeTop);
  const at = focusStop();
  let destination = $derived(piece.destination);
  let form = $derived(piece.form);
  let pictured = $derived(form !== "row");
  let glance = $derived(glanceOf(destination));
  let video = $derived(kindOf(destination) === "video");
  let length = $derived(video ? glance?.facts.find((one) => one.kind === "duration") : undefined);
  let fact = $derived(length && pictured ? null : nodeFact(destination));
  let said = $derived(cardText(destination));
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
  // A row with nothing of its own to say shows its picture beside its title instead.
  let thumb = $derived(form === "row" && !said.text && !!wanted);
  let picture = $derived((pictured || thumb) && near && wanted !== broken ? wanted : null);
  let loaded = $state<string | null>(null);
  let shownPicture = $derived(!!picture && loaded === picture);
  let opened = $derived(!!destination.opened);
  let open = $derived(!!destination.opened?.tab);
  let selected = $derived(host.selected.has(piece.stop));
  let lines = $derived(form === "lead" ? (social.length ? 4 : 5) : 4);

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

{#if piece.expandable && !piece.expanded}<span class="stack" aria-hidden="true"></span>{/if}
<div
  class="destination {form}"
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
  {#if pictured}
    <span class="picture">
      {#if picture}
        <img
          src={picture}
          alt=""
          decoding="async"
          draggable="false"
          class:shown={shownPicture}
          onload={() => (loaded = picture)}
          onerror={() => (broken = picture)}
        />
      {/if}
      {#if video && shownPicture}
        <span class="disc" aria-hidden="true"><Icon icon={PlayIcon} size={14} /></span>
        {#if length}<span class="length">{duration(length.seconds)}</span>{/if}
      {/if}
    </span>
  {/if}
  <span class="words">
    <span class="meta">
      <Mark {image} name={destination.site} host={destination.host} size={16} />
      <span class="name" dir="auto">{destination.site}</span>
      {#if open}<span class="state">{m.map_open_now()}</span>
      {:else if fact}<span class="fact">{fact}</span>{/if}
    </span>
    <span class="said">
      <span class="body" style:-webkit-line-clamp={lines} style:line-clamp={lines}
        ><span class="title" dir="auto">{destination.title}</span>{#if said.text}<br /><span
            class="text"
            class:quiet={said.quiet}
            dir="auto">{said.text}</span
          >{/if}</span
      >
      {#if thumb}
        <span class="thumb">
          {#if picture}
            <img
              src={picture}
              alt=""
              decoding="async"
              draggable="false"
              class:shown={shownPicture}
              onload={() => (loaded = picture)}
              onerror={() => (broken = picture)}
            />
          {/if}
          {#if video && shownPicture}
            <span class="disc small" aria-hidden="true"><Icon icon={PlayIcon} size={10} /></span>
          {/if}
        </span>
      {/if}
    </span>
    {#if social.length}
      <span class="social" role="group" aria-label={m.map_profiles({ site: destination.site })}>
        {#each social as one (one.stop)}
          <IconButton
            icon={NETWORK_MARK[one.network]}
            size={16}
            buttonSize={MAP.social.size}
            tabindex={-1}
            label={NETWORK_NAME[one.network]}
            {@attach at(one.stop)}
            onclick={(event) => {
              event.stopPropagation();
              top.intent({ kind: "social", search: search.id, place: "0", network: one.network });
            }}
            onkeydown={(event) => {
              event.stopPropagation();
              mapKey(event, {
                host,
                search: search.id,
                stop: one.stop,
                moves: movesOf?.(one.stop) ?? {},
                destination: null,
              });
            }}
          />
        {/each}
      </span>
    {/if}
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
  /* A page says what is in it: its site and one fact, its title, then the
     first thing it says. A branch's lead with a real picture stands taller,
     and the site the query named carries its sections as chips. */
  .destination {
    position: relative;
    display: flex;
    flex-direction: column;
    box-sizing: border-box;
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

  .picture {
    position: relative;
    display: block;
    flex: none;
    inline-size: 100%;
    block-size: 128px;
    overflow: hidden;
    background: var(--color-fill);
  }

  .lead .picture {
    block-size: 120px;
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
    inline-size: 34px;
    block-size: 34px;
    margin: -17px 0 0 -17px;
    border-radius: 50%;
    background: color-mix(in oklab, var(--color-float) 92%, transparent);
    color: var(--color-text);
  }

  .length {
    position: absolute;
    inset-block-end: 8px;
    inset-inline-end: 8px;
    padding: 1px 6px;
    border-radius: var(--radius-inset);
    background: color-mix(in oklab, black 72%, transparent);
    color: white;
    font-size: var(--text-caption);
    font-weight: 600;
    font-variant-numeric: tabular-nums;
    line-height: 16px;
  }

  .words {
    display: flex;
    flex: 1;
    flex-direction: column;
    gap: 7px;
    min-block-size: 0;
    padding: 12px 14px;
  }

  .meta {
    display: flex;
    flex: none;
    align-items: center;
    gap: 7px;
    min-inline-size: 0;
    color: var(--color-muted);
    font-size: var(--text-caption);
    font-weight: 500;
    line-height: 16px;
  }

  .name {
    flex: 0 1 auto;
    min-inline-size: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .fact,
  .state {
    flex: none;
    margin-inline-start: auto;
    color: var(--color-faint);
    font-variant-numeric: tabular-nums;
  }

  .state {
    color: var(--color-text);
    font-weight: 600;
  }

  .said {
    display: flex;
    gap: 12px;
    min-block-size: 0;
  }

  .thumb {
    position: relative;
    flex: none;
    inline-size: 112px;
    block-size: 63px;
    overflow: hidden;
    border-radius: var(--radius-inset);
    background: var(--color-fill);
  }

  .disc.small {
    inline-size: 24px;
    block-size: 24px;
    margin: -12px 0 0 -12px;
  }

  /* The title and the page's own words share one measure: a short title
     leaves the words more lines. */
  .body {
    display: -webkit-box;
    flex: 1;
    min-inline-size: 0;
    overflow: hidden;
    -webkit-box-orient: vertical;
    overflow-wrap: anywhere;
  }

  .title {
    font-size: 14px;
    font-weight: 600;
    line-height: 19px;
    letter-spacing: -0.005em;
  }

  .lead .title {
    font-size: var(--text-card-title);
    line-height: 20px;
  }

  .text {
    color: var(--color-muted);
    font-size: 12.5px;
    line-height: 18px;
  }

  .text.quiet {
    color: var(--color-faint);
  }

  .visited .title {
    color: var(--color-muted);
    font-weight: 500;
  }

  .social {
    display: flex;
    flex: none;
    gap: 2px;
    margin-block-start: auto;
    margin-inline-start: -6px;
  }

  /* The profiles' marks stay a step quieter than the site until one is pointed at. */
  .social :global(.icon-button:not(:hover)) {
    color: var(--color-label-secondary);
  }

  .chevron {
    position: absolute;
    inset-block-start: 52px;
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
