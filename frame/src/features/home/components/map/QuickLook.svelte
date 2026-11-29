<script lang="ts">
  import { onMount } from "svelte";
  import { SvelteMap, SvelteSet } from "svelte/reactivity";
  import { FocusHeader, FocusView } from "$shared/ui/Focus";
  import * as m from "$shared/i18n/messages";
  import type { IconRef } from "$shared/ipc/bindings";
  import { type Destination, type MapSearch, type ReadingState, type Run } from "$domain/home";
  import type { MapHost } from "../../lib/map/host.svelte";
  import { cardId } from "../../lib/map/layout";
  import { day, glanceOf } from "../../lib/map/words";
  import Mark from "../nodes/Mark.svelte";
  import Plate from "./Plate.svelte";

  let {
    host,
    search,
    destination,
    reading,
    bounds,
    behind,
    icon,
  }: {
    host: MapHost;
    search: MapSearch;
    destination: Destination;
    reading: ReadingState | null;
    bounds: DOMRect;
    behind: HTMLElement | null;
    icon: (ref: IconRef | null) => ImageData | null;
  } = $props();
  let view = $state<ReturnType<typeof FocusView>>();
  let image = $derived(icon(destination.icon));
  let glance = $derived(glanceOf(destination));
  let read = $derived(reading?.state === "read" ? reading.reading : null);
  let offline = $derived(reading?.state === "failed" && reading.failure === "offline");
  let refused = $derived(reading?.state === "failed" && !offline);
  let byline = $derived.by(() => {
    if (!read) return "";
    const parts = [read.byline, read.published ? day(read.published) : null];
    if (read.minutes > 0) parts.push(m.map_minutes({ count: read.minutes }));
    return parts.filter(Boolean).join(" · ");
  });
  const open = () => {
    host.open(search.id, destination.id);
    view?.close();
  };
  const link = (run: Run, event: MouseEvent | KeyboardEvent) => {
    if (run.link === null) return;
    void host.domain.openReadingLink(
      search.id,
      destination.id,
      run.link,
      event.metaKey || event.ctrlKey,
    );
  };

  // Pictures load as they come near, four at a time, and let go of their pixels once scrolled past.
  const IN_FLIGHT = 4;
  const sources = new SvelteMap<number, string | null>();
  const near = new SvelteMap<number, boolean>();
  const loaded = new SvelteSet<number>();
  /** Pictures that could not be had: their slot closes rather than stand empty. */
  const failed = new SvelteSet<number>();
  const broken = new SvelteSet<string>();
  let leadLoaded = $state<string | null>(null);
  // The lead picture: the reading's own once it is in, the one the map already
  // holds until then; with neither, there is no slot at all.
  let lead = $derived.by(() => {
    const own = read && read.lead !== null ? sources.get(read.lead) : undefined;
    return (
      [own, destination.card, destination.picture].find(
        (one): one is string => typeof one === "string" && !broken.has(one),
      ) ?? null
    );
  });
  let asking = 0;
  const queue: number[] = [];
  function ask(index: number) {
    if (sources.has(index) || queue.includes(index)) return;
    queue.push(index);
    pump();
  }
  function pump() {
    while (asking < IN_FLIGHT && queue.length) {
      const index = queue.shift()!;
      asking++;
      void host.domain.readingImage(search.id, destination.id, index).then((source) => {
        asking--;
        sources.set(index, source);
        if (!source) failed.add(index);
        pump();
      });
    }
  }
  let watch: IntersectionObserver | null = null;
  let article = $state<HTMLElement>();
  // What was behind is made inert as it opens, so the keyboard comes in with it.
  onMount(() => article?.closest<HTMLElement>('[role="dialog"]')?.focus({ preventScroll: true }));
  onMount(() => {
    watch = new IntersectionObserver(
      (seen) => {
        for (const entry of seen) {
          const index = Number((entry.target as HTMLElement).dataset.image);
          near.set(index, entry.isIntersecting);
          if (entry.isIntersecting) ask(index);
        }
      },
      { rootMargin: "50% 0px" },
    );
    return () => watch?.disconnect();
  });
  const watched = (element: HTMLElement) => {
    watch?.observe(element);
    return () => watch?.unobserve(element);
  };
  $effect(() => {
    const first = read?.lead;
    if (first !== null && first !== undefined) ask(first);
  });

  // Space closes it again wherever the keyboard is in it, as it opened; Enter opens the page.
  function keys(event: KeyboardEvent) {
    if (event.defaultPrevented || event.metaKey || event.ctrlKey || event.altKey) return;
    const target = event.target instanceof HTMLElement ? event.target : null;
    const inside = target === document.body || !!target?.closest('[role="dialog"]');
    if (!target || !inside || target.closest("input, textarea, [contenteditable]")) return;
    if (event.key === " ") {
      event.preventDefault();
      view?.close();
    } else if (event.key === "Enter" && !offline && !target.closest("button, a")) {
      event.preventDefault();
      open();
    }
  }
</script>

{#snippet runs(list: readonly Run[])}{#each list as run, n (n)}{#if run.link !== null}<button
        type="button"
        class="link"
        class:strong={run.strong}
        class:em={run.emphasis}
        onclick={(event) => link(run, event)}>{run.text}</button
      >{:else if run.code}<code>{run.text}</code>{:else if run.strong}<strong>{run.text}</strong
      >{:else if run.emphasis}<em>{run.text}</em>{:else}{run.text}{/if}{/each}{/snippet}

{#snippet picture(index: number, ratio: number, alt: string | null)}
  {#if !failed.has(index)}<span
      class="image"
      style:aspect-ratio={String(ratio)}
      data-image={index}
      {@attach watched}
    >
      {#if near.get(index) && sources.get(index)}<img
          src={sources.get(index)}
          alt={alt ?? ""}
          decoding="async"
          loading="lazy"
          class:shown={loaded.has(index)}
          onload={() => loaded.add(index)}
          onerror={() => failed.add(index)}
        />{/if}
    </span>{/if}
{/snippet}

{#snippet leadPicture()}
  {#if lead}<span class="image lead" style:aspect-ratio="16 / 9">
      <Plate
        {image}
        name={destination.site}
        host={destination.host}
        colour={destination.colour}
        mark={36}
      />
      <img
        src={lead}
        alt=""
        decoding="async"
        class:shown={leadLoaded === lead}
        onload={() => (leadLoaded = lead)}
        onerror={() => broken.add(lead)}
      />
    </span>{/if}
{/snippet}

<svelte:window onkeydown={keys} />

<FocusView
  bind:this={view}
  source={cardId(search.id, destination.id)}
  {bounds}
  {behind}
  kind="map-quick-look"
  preferred={{ width: 760, height: bounds.height - 96 }}
  hug={false}
  title={destination.title}
  onclose={() => host.closeLook()}
>
  <FocusHeader
    kind={destination.site}
    title={read?.title ?? glance?.title ?? destination.title}
    primary={{ label: m.map_open(), onclick: open, disabled: offline }}
  >
    {#snippet leading()}<Mark
        {image}
        name={destination.site}
        host={destination.host}
        size={16}
      />{/snippet}
  </FocusHeader>
  <article class="reading" bind:this={article}>
    {#if read}
      {#if byline}<p class="byline">{byline}</p>{/if}
      {@render leadPicture()}
      {#each read.blocks as block, n (n)}
        {#if block.kind === "heading"}
          {#if block.level === 2}<h2 dir="auto">{block.text}</h2>
          {:else if block.level === 3}<h3 dir="auto">{block.text}</h3>
          {:else}<h4 dir="auto">{block.text}</h4>{/if}
        {:else if block.kind === "paragraph"}<p dir="auto">{@render runs(block.runs)}</p>
        {:else if block.kind === "quote"}<blockquote dir="auto">
            {@render runs(block.runs)}
          </blockquote>
        {:else if block.kind === "list"}
          {#if block.ordered}<ol>
              {#each block.items as item, k (k)}<li dir="auto">{@render runs(item)}</li>{/each}
            </ol>
          {:else}<ul>
              {#each block.items as item, k (k)}<li dir="auto">{@render runs(item)}</li>{/each}
            </ul>{/if}
        {:else if block.kind === "code"}<pre><code>{block.text}</code></pre>
        {:else if block.kind === "image"}
          <figure>
            {@render picture(block.index, block.ratio, block.alt)}
            {#if block.caption}<figcaption dir="auto">{block.caption}</figcaption>{/if}
          </figure>
        {:else if block.kind === "table"}
          <div class="table">
            <table>
              {#if block.header.length}<thead
                  ><tr
                    >{#each block.header as cell, k (k)}<th dir="auto">{cell}</th>{/each}</tr
                  ></thead
                >{/if}
              <tbody>
                {#each block.rows as row, k (k)}<tr
                    >{#each row as cell, c (c)}<td dir="auto">{cell}</td>{/each}</tr
                  >{/each}
              </tbody>
            </table>
          </div>
        {:else if block.kind === "rule"}<hr />{/if}
      {/each}
      {#if read.truncated}
        <p class="end">{m.map_rest_on_page()}</p>
        <button type="button" class="open" onclick={open}>{m.map_open()}</button>
      {/if}
    {:else if refused}
      <p class="said">{m.map_cant_show()}</p>
      <button type="button" class="open" onclick={open}>{m.map_open()}</button>
    {:else if offline}
      <p class="said">{m.map_offline()}</p>
    {:else}
      {@render leadPicture()}
      {#if glance?.text ?? destination.snippet}<p dir="auto">
          {glance?.text ?? destination.snippet}
        </p>{/if}
      <span class="placeholder" aria-hidden="true"></span>
      <span class="placeholder short" aria-hidden="true"></span>
    {/if}
  </article>
</FocusView>

<style>
  .reading {
    max-inline-size: 68ch;
    margin: 0 auto;
    padding-block: 8px 48px;
    color: var(--color-text);
    font-size: var(--text-reading);
    line-height: 1.6;
    animation: body-in var(--motion-base) var(--ease-out);
  }

  .reading > :global(*) {
    margin-block: 0 16px;
  }

  .byline,
  figcaption {
    color: var(--color-muted);
    font-size: var(--text-label);
    line-height: 16px;
  }

  h2 {
    margin-block-start: 28px;
    font-size: var(--text-title);
    font-weight: 600;
    line-height: 28px;
  }

  h3 {
    margin-block-start: 24px;
    font-size: 17px;
    font-weight: 600;
    line-height: 24px;
  }

  h4 {
    font-size: var(--text-reading);
    font-weight: 600;
  }

  blockquote {
    margin-inline: 0;
    padding-inline-start: 14px;
    border-inline-start: 2px solid var(--color-border);
    color: var(--color-muted);
  }

  ul,
  ol {
    padding-inline-start: 22px;
  }

  pre {
    padding: 12px 14px;
    overflow-x: auto;
    border-radius: var(--radius-row);
    background: var(--color-surface-raised, var(--color-fill));
    font-family: var(--font-mono);
    font-size: 13px;
    line-height: 1.5;
  }

  code {
    font-family: var(--font-mono);
    font-size: 0.87em;
  }

  /* A picture's room is held while it loads, so the text never jumps; it
     fades in, and one that cannot be had takes its room away again. */
  .image {
    position: relative;
    display: block;
    inline-size: 100%;
    overflow: hidden;
    border-radius: var(--radius-row);
  }

  .image img {
    position: relative;
    display: block;
    inline-size: 100%;
    block-size: 100%;
    object-fit: cover;
    opacity: 0;
    transition: opacity var(--motion-base) var(--ease-out);
  }

  .image img.shown {
    opacity: 1;
  }

  figure {
    margin-inline: 0;
  }

  figcaption {
    margin-block-start: 6px;
  }

  .table {
    overflow-x: auto;
  }

  table {
    border-collapse: collapse;
    font-size: var(--text-label);
    line-height: 16px;
  }

  th,
  td {
    padding: 6px 10px;
    border-block-end: 1px solid var(--color-border);
    text-align: start;
    vertical-align: top;
  }

  th {
    font-weight: 600;
  }

  hr {
    border: 0;
    border-block-start: 1px solid var(--color-border);
  }

  .link {
    display: inline;
    padding: 0;
    border: 0;
    background: none;
    color: inherit;
    font: inherit;
    text-decoration: underline;
    text-decoration-color: color-mix(in oklab, currentcolor 40%, transparent);
    text-underline-offset: 2px;
    cursor: default;
  }

  .link:hover {
    text-decoration-color: currentcolor;
  }

  .link:focus-visible {
    outline: 2px solid var(--color-ring);
    outline-offset: 2px;
    border-radius: 2px;
  }

  .said,
  .end {
    color: var(--color-muted);
    font-size: var(--text-body);
  }

  .open {
    block-size: 30px;
    padding-inline: 14px;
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

  .placeholder {
    display: block;
    inline-size: 100%;
    block-size: 12px;
    border-radius: var(--radius-capsule);
    background: var(--color-fill);
  }

  .placeholder.short {
    inline-size: 62%;
  }

  @keyframes body-in {
    from {
      opacity: 0;
    }
  }

  @media (prefers-reduced-motion: reduce) {
    .reading {
      animation-duration: var(--motion-fast);
    }

    .image img {
      transition-duration: var(--motion-fast);
    }
  }
</style>
