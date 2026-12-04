<script lang="ts">
  import { getContext } from "svelte";
  import { ArrowUpRight01Icon } from "@hugeicons/core-free-icons";
  import { focusStop } from "$shared/canvas";
  import Icon from "$shared/ui/Icon";
  import * as m from "$shared/i18n/messages";
  import type { MapSearch } from "$domain/home";
  import type { MapHost } from "../../lib/map/host.svelte";
  import { mapKey } from "../../lib/map/keyboard";
  import type { MapMoves } from "../../lib/map/keys";
  import type { MapPiece } from "../../lib/map/layout";
  import { homeTop, type HomeTop } from "../../lib/context";
  import Mark from "../nodes/Mark.svelte";

  let {
    search,
    piece,
    moves,
    host,
  }: {
    search: MapSearch;
    piece: Extract<MapPiece, { kind: "sub" | "more" }>;
    moves: MapMoves;
    host: MapHost;
  } = $props();
  const at = focusStop();
  const top = getContext<HomeTop>(homeTop);
  let parent = $derived(piece.parent.slice(piece.parent.indexOf("/") + 1));
  // Each subpage wears its site's mark, so it reads as that site's page.
  let site = $derived(search.destinations.find((one) => one.id === parent) ?? null);
  let image = $derived(site ? top.icon(site.icon) : null);
  let sub = $derived(piece.kind === "sub" ? piece.sub : null);
  let label = $derived(
    sub ? sub.label : m.map_more_subpages({ count: piece.kind === "more" ? piece.count : 0 }),
  );

  function click(event: MouseEvent) {
    if (sub) host.openSub(search.id, sub, event.metaKey || event.ctrlKey);
    else host.show(search.id, parent);
  }
</script>

<div
  class="sub"
  class:more={!sub}
  class:visited={sub?.tab !== null && sub?.tab !== undefined}
  role="button"
  tabindex="-1"
  aria-label={sub?.tab ? `${label}, ${m.home_page_open()}` : label}
  {@attach at(piece.stop)}
  onclick={click}
  onkeydown={(event) =>
    mapKey(event, {
      host,
      search: search.id,
      stop: piece.stop,
      moves,
      destination: parent,
      looks: false,
    })}
>
  {#if sub && site}<Mark {image} name={site.site} host={site.host} size={12} />{/if}
  <span class="label" dir="auto">{label}</span>
  {#if sub?.host}<span class="host" dir="auto">{sub.host}</span>{/if}
  {#if sub?.tab}<span class="state" aria-hidden="true">{m.map_open_now()}</span>
  {:else if sub?.tab === ""}<span class="glyph" aria-hidden="true"
      ><Icon icon={ArrowUpRight01Icon} size={11} /></span
    >{/if}
</div>

<style>
  .sub {
    display: flex;
    align-items: center;
    gap: 6px;
    box-sizing: border-box;
    inline-size: 100%;
    block-size: 100%;
    padding-inline: 8px 10px;
    border-radius: var(--radius-inset);
    background: var(--home-object);
    box-shadow: var(--shadow-home-object);
    color: var(--color-text);
    font-size: var(--text-label);
    line-height: 16px;
    cursor: default;
    transition: scale var(--motion-instant) var(--ease-press);
  }

  .sub:hover {
    background: color-mix(in oklab, var(--home-object) 92%, var(--color-text));
  }

  .sub:active {
    scale: 0.985;
  }

  .sub:focus-visible {
    outline: 2px solid var(--color-ring);
    outline-offset: 2px;
  }

  .more {
    background: transparent;
    box-shadow: none;
    color: var(--color-muted);
  }

  .label {
    flex: 1;
    min-inline-size: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .visited .label {
    color: var(--color-muted);
  }

  .host {
    flex: none;
    max-inline-size: 40%;
    overflow: hidden;
    color: var(--color-faint);
    font-size: var(--text-caption);
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .state {
    flex: none;
    margin-inline-start: auto;
    color: var(--color-text);
    font-size: var(--text-caption);
    font-weight: 600;
  }

  .glyph {
    display: flex;
    flex: none;
    color: var(--color-faint);
  }

  @media (prefers-reduced-motion: reduce) {
    .sub:active {
      scale: none;
    }
  }
</style>
