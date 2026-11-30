<script lang="ts">
  import { untrack } from "svelte";
  import { Add01Icon, Radar01Icon, SparklesIcon, ViewIcon } from "@hugeicons/core-free-icons";
  import Button from "$shared/ui/Button";
  import IconButton from "$shared/ui/IconButton";
  import ListRow from "$shared/ui/ListRow";
  import { IS_MAC } from "$shared/platform";
  import * as m from "$shared/i18n/messages";
  import type { IconRef } from "$shared/ipc/bindings";
  import type { Destination, MapSearch } from "$domain/home";
  import type { MapHost } from "../../lib/map/host.svelte";
  import { subsOf } from "../../lib/map/layout";
  import { pictureFit, type PictureFit } from "../../lib/map/picture";
  import { LEAD_SUBS, MAP } from "../../lib/map/size";
  import { day, factRow, glanceOf, glanceText, newestDate } from "../../lib/map/words";
  import Mark from "../nodes/Mark.svelte";
  import Wash from "./Wash.svelte";

  let {
    host,
    search,
    destination,
    x,
    y,
    width = MAP.card.width,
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
    width?: number;
    /** The side of the node it stands on, so it grows from there. */
    side: "right" | "left";
    /** The most the room lets it grow to. */
    maxHeight?: number;
    icon: (ref: IconRef | null) => ImageData | null;
    onheight?: (height: number) => void;
  } = $props();
  let glance = $derived(glanceOf(destination));
  let text = $derived(glanceText(destination));
  let reading = $derived(destination.glance === "reading");
  // A card shown while its page is read keeps the summary's room, so the words land without a jump.
  const held = untrack(() => destination.glance === "reading");
  let fromResults = $derived(!glance && !!text && !reading);
  let published = $derived(newestDate(glance));
  let facts = $derived(
    (glance?.facts ?? [])
      .filter((one) => !(one.kind === "date" && one.which !== "starts"))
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
  let loaded = $state<{ source: string; fit: PictureFit } | null>(null);
  let shown = $derived(loaded?.source === picture ? loaded : null);
  let image = $derived(icon(destination.icon));
  let height = $state(0);
  $effect(() => onheight?.(height));
  const enter = IS_MAC ? "↩" : "Enter";
  const background = (event: MouseEvent) => (IS_MAC ? event.metaKey : event.ctrlKey);
</script>

<!-- A pointer surface: the keyboard acts through the node it stands for, so a press never takes focus from it. -->
<div
  class="card"
  class:left={side === "left"}
  role="group"
  aria-label={m.map_card_name({ title: destination.title })}
  style:left={`${x}px`}
  style:top={`${y}px`}
  style:inline-size={`${width}px`}
  style:max-block-size={`${maxHeight}px`}
  bind:offsetHeight={height}
  onpointerenter={() => host.onCard(true)}
  onpointerleave={() => host.onCard(false)}
  onpointerdown={(event) => event.preventDefault()}
>
  {#if picture}<span class="picture" data-fit={shown?.fit}>
      <Wash colour={destination.colour} />
      <img
        src={picture}
        alt=""
        decoding="async"
        draggable="false"
        class:shown={!!shown}
        onload={(event) =>
          (loaded = { source: picture, fit: pictureFit(event.currentTarget as HTMLImageElement) })}
        onerror={() => (broken = picture)}
      />
    </span>{/if}
  <div class="head">
    <p class="title" dir="auto">{glance?.title ?? destination.title}</p>
    <p class="site">
      <Mark {image} name={destination.site} host={destination.host} size={14} />
      <span class="name" dir="auto">{glance?.site ?? destination.site}</span>
      {#if published}<span class="date">· {day(published)}</span>{/if}
    </p>
  </div>
  {#if text || reading || held}
    <div class="summary" class:held aria-busy={reading || undefined}>
      {#if text}<p class="text" dir="auto">{text}</p>
        {#if fromResults}<p class="caption">{m.map_from_results()}</p>{/if}
      {:else if reading}<span class="lines" aria-hidden="true"><i></i><i></i><i></i></span>{/if}
    </div>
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
          <ListRow
            size="compact"
            label={sub.label}
            tabindex={-1}
            onclick={(event) => host.openSub(search.id, sub, background(event))}
          >
            {#snippet trailing()}{#if sub.host}<span dir="auto">{sub.host}</span>{/if}{/snippet}
          </ListRow>
        </li>
      {/each}
    </ul>
  {/if}
  <div class="actions">
    <IconButton
      icon={ViewIcon}
      buttonSize={24}
      tabindex={-1}
      label={m.map_quick_look()}
      shortcut="Space"
      aria-keyshortcuts="Space"
      onclick={() => host.toggleLook(search.id, destination.id)}
    />
    <IconButton
      icon={Add01Icon}
      buttonSize={24}
      tabindex={-1}
      label={m.map_add_to_desk()}
      shortcut="A"
      aria-keyshortcuts="A"
      onclick={() => host.keep(search.id, destination.id)}
    />
    <IconButton
      icon={Radar01Icon}
      buttonSize={24}
      tabindex={-1}
      label={m.automation_watch_this()}
      shortcut="W"
      aria-keyshortcuts="W"
      onclick={() => host.watch(search.id, destination.id)}
    />
    {#if host.canAsk()}<IconButton
        icon={SparklesIcon}
        buttonSize={24}
        tabindex={-1}
        label={m.map_ask()}
        shortcut={IS_MAC ? "⌘↩" : "Ctrl+Enter"}
        aria-keyshortcuts={IS_MAC ? "Meta+Enter" : "Control+Enter"}
        onclick={() => host.ask(search.id, destination.id)}
      />{/if}
    <Button
      variant="primary"
      class="open"
      tabindex={-1}
      shortcut={[enter]}
      aria-keyshortcuts="Enter"
      onclick={(event) => host.open(search.id, destination.id, background(event))}
      >{m.map_open()}</Button
    >
  </div>
</div>

<style>
  .card {
    position: absolute;
    z-index: 4;
    display: flex;
    flex-direction: column;
    gap: 12px;
    box-sizing: border-box;
    padding: 12px;
    overflow: hidden;
    border-radius: var(--radius-card);
    background: var(--color-raised);
    box-shadow: var(--shadow-popover);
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

  /* One slot for every picture: a wide one fills it, a tall one shows its top,
     a small one or a banner sits whole on the wash instead of blurring up. */
  .picture {
    position: relative;
    display: block;
    flex: none;
    inline-size: 100%;
    aspect-ratio: 16 / 9;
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

  [data-fit="tall"] img {
    object-position: center top;
  }

  [data-fit="whole"] img {
    object-fit: scale-down;
  }

  .head {
    display: flex;
    flex-direction: column;
    gap: 4px;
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

  .site {
    display: flex;
    align-items: center;
    gap: 6px;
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

  .summary {
    display: flex;
    flex-direction: column;
    gap: 4px;
    margin-block-start: -4px;
  }

  /* Three lines of the summary, held from the moment it is asked for. */
  .summary.held {
    min-block-size: 57px;
  }

  .text {
    display: -webkit-box;
    overflow: hidden;
    font-size: var(--text-body);
    line-height: 19px;
    -webkit-box-orient: vertical;
    -webkit-line-clamp: 3;
    line-clamp: 3;
  }

  .caption {
    color: var(--color-faint);
    font-size: var(--text-caption);
    line-height: 14px;
  }

  /* Placeholder lines on the text's own 19px line box. */
  .lines {
    display: grid;
    grid-auto-rows: 19px;
    align-items: center;
  }

  .lines i {
    block-size: 8px;
    border-radius: var(--radius-capsule);
    background: var(--color-fill);
  }

  .lines i:last-child {
    inline-size: 58%;
  }

  .facts {
    display: grid;
    grid-template-columns: 1fr 1fr;
    gap: 8px 12px;
    margin: 0;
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
    margin: -4px -6px;
    padding: 0;
    overflow: auto;
    list-style: none;
  }

  /* One row at every width: the quiet glyphs line up with the text above, Open stands at the end. */
  .actions {
    display: flex;
    flex: none;
    align-items: center;
    gap: 2px;
    min-inline-size: 0;
    margin-inline-start: -4px;
  }

  .actions :global(.open) {
    flex: none;
    margin-inline-start: auto;
  }

  @keyframes card-in {
    from {
      opacity: 0;
      scale: 0.98;
    }
  }

  @keyframes card-fade {
    from {
      opacity: 0;
    }
  }

  @media (prefers-reduced-motion: reduce) {
    .card {
      animation-name: card-fade;
    }

    img {
      transition-duration: var(--motion-fast);
    }
  }

  :global(:root[data-reduce-motion="true"]) .card {
    animation-name: card-fade;
  }

  :global(:root[data-reduce-motion="true"]) img {
    transition-duration: var(--motion-fast);
  }
</style>
