<script lang="ts">
  import { getContext } from "svelte";
  import { canvasFar, focusStop } from "$shared/canvas";
  import * as m from "$shared/i18n/messages";
  import type { MapSearch } from "$domain/home";
  import { homeTop, type HomeTop } from "../../lib/context";
  import type { MapHost } from "../../lib/map/host.svelte";
  import { mapKey } from "../../lib/map/keyboard";
  import type { MapMoves } from "../../lib/map/keys";
  import type { PathPiece } from "../../lib/map/path";
  import { MAP } from "../../lib/map/size";
  import Mark from "../nodes/Mark.svelte";
  import Sheet from "../nodes/Sheet.svelte";

  let {
    search,
    piece,
    moves,
    near,
    host,
  }: {
    search: MapSearch;
    piece: PathPiece;
    moves: MapMoves;
    near: boolean;
    host: MapHost;
  } = $props();
  const top = getContext<HomeTop>(homeTop);
  const far = getContext<{ far: boolean } | undefined>(canvasFar);
  const at = focusStop();
  let page = $derived(piece.page);
  let image = $derived(top.icon(page.icon));
  let open = $derived(!!page.tab);
  const go = () => top.intent({ kind: "page", search: search.id, page: page.id });
</script>

<div
  class="page"
  class:closed={!open}
  role="button"
  tabindex="-1"
  aria-label={`${page.title}, ${page.host}. ${open ? m.home_page_open() : m.home_page_kept()}`}
  {@attach at(piece.stop)}
  onclick={go}
  onkeydown={(event) =>
    mapKey(event, { host, search: search.id, stop: piece.stop, moves, destination: null })}
>
  <Sheet
    picture={near ? page.picture : null}
    preview={near ? (page.preview ?? null) : null}
    width={MAP.page.width}
    height={MAP.page.picture}
  >
    <span class="face"><Mark {image} name={page.host} host={page.host} size={28} /></span>
  </Sheet>
  {#if !far?.far}
    <span class="caption">
      <span class="title" dir="auto">{page.title || page.host}</span>
      <span class="meta">
        <Mark {image} name={page.host} host={page.host} size={12} />
        <span class="host" dir="auto">{page.host}</span>
        {#if open}<span class="state">{m.map_open_now()}</span>{/if}
      </span>
    </span>
  {/if}
</div>

<style>
  .page {
    display: flex;
    flex-direction: column;
    gap: 8px;
    inline-size: 100%;
    block-size: 100%;
    border-radius: var(--home-sheet-radius);
    cursor: default;
    transition:
      translate var(--motion-fast) var(--ease-out),
      scale var(--motion-instant) var(--ease-press);
  }

  .page:hover {
    translate: 0 -2px;
  }

  .page:active {
    scale: 0.985;
  }

  .page:focus-visible {
    outline: 2px solid var(--color-ring);
    outline-offset: 2px;
  }

  .face {
    position: absolute;
    inset: 0;
    display: flex;
    align-items: center;
    justify-content: center;
  }

  .caption {
    display: grid;
    gap: 3px;
    min-inline-size: 0;
    padding-inline: 2px;
  }

  .title {
    display: -webkit-box;
    overflow: hidden;
    color: var(--color-text);
    font-size: var(--text-label);
    font-weight: 600;
    line-height: 16px;
    -webkit-box-orient: vertical;
    -webkit-line-clamp: 2;
    line-clamp: 2;
  }

  .closed .title {
    color: var(--color-label-secondary);
  }

  .meta {
    display: flex;
    align-items: center;
    gap: 6px;
    min-inline-size: 0;
    color: var(--color-faint);
    font-size: var(--text-caption);
    line-height: 14px;
  }

  .host {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .state {
    flex: none;
    margin-inline-start: auto;
    color: var(--color-muted);
  }

  @media (prefers-reduced-motion: reduce) {
    .page {
      transition: none;
    }
  }

  :global(:root[data-reduce-motion="true"]) .page {
    transition: none;
  }
</style>
