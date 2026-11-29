<script lang="ts">
  import { onMount } from "svelte";
  import type { CanvasItem } from "../../lib/canvas-model";
  import { pictureUrl } from "$domain/resources";
  import HostGlyph from "./HostGlyph.svelte";
  import AccountBadge from "./AccountBadge.svelte";
  import NeedsYou from "../run/NeedsYou.svelte";
  import Icon from "$shared/ui/Icon";
  import { GlobalIcon } from "../../lib/icons";
  import * as m from "$shared/i18n/messages";
  let {
    item,
    selected,
    onplay,
    onhelp,
    onwait,
  }: {
    item: CanvasItem;
    selected: boolean;
    onplay?: () => void;
    onhelp?: () => void;
    onwait?: () => void;
  } = $props();
  let root: HTMLElement,
    visible = $state(false),
    loaded = $state<string | null>(null),
    misses = $state.raw<readonly string[]>([]);
  onMount(() => {
    const observer = new IntersectionObserver((entries) => {
      visible = entries[0]?.isIntersecting ?? false;
    });
    observer.observe(root);
    return () => observer.disconnect();
  });
  const site = $derived(item.page?.host || item.detail.replace(/^https?:\/\//u, ""));
  const link = $derived(item.type === "link");
  const image = $derived(item.image && pictureUrl(item.image, 640));
  const sources = $derived(
    item.unavailable
      ? []
      : link
        ? [image, item.preview, item.page?.frame]
        : [item.page?.frame, item.preview, image],
  );
  const source = $derived(sources.find((url): url is string => !!url && !misses.includes(url)));
</script>

<article
  bind:this={root}
  data-card-id={item.id}
  class="site work-drag-handle"
  class:selected
  class:link
>
  {#if !link}<header>
      <HostGlyph host={site} icon={item.icon} size={14} /><span>{site}</span
      >{#if item.page?.account}<AccountBadge host={item.page.account} />{/if}{#if item.page?.live}<i
          aria-label={m.desk_session_working()}
        ></i>{/if}
    </header>{/if}
  <div class="picture" class:fallback={!source} class:video={item.video}>
    {#if source && visible}{#key source}<img
          src={source}
          loading="lazy"
          decoding="async"
          alt=""
          draggable="false"
          class:loaded={loaded === source}
          onload={async (e) => {
            const img = e.currentTarget as HTMLImageElement,
              src = source;
            try {
              await img.decode();
              if (img.isConnected) loaded = src ?? null;
            } catch {
              if (src && img.isConnected) misses = [...misses.slice(-2), src];
            }
          }}
          onerror={() => {
            if (source) misses = [...misses.slice(-2), source];
          }}
        />{/key}
    {:else if !source}<span class="fallback-mark"
        ><HostGlyph host={site} icon={item.icon} size={24} /><span class="globe"
          ><Icon icon={GlobalIcon} size={20} /></span
        ></span
      >{/if}
    {#if item.video}<button
        class="play nodrag nopan"
        aria-label={m.work_env_play_video({ title: item.title })}
        onclick={onplay}>▶</button
      >{/if}
    {#if item.page?.human?.phase === "waiting_for_human"}<div class="needs">
        <NeedsYou page={item.page.human} host={site} url={item.page.url} onopen={onhelp} {onwait} />
      </div>{/if}
  </div>
  <div class="title">{item.unavailable ? m.desk_couldnt_read() : item.title}</div>
  {#if link}<footer><HostGlyph host={site} icon={item.icon} size={12} />{site}</footer>{/if}
</article>

<style>
  .site {
    box-sizing: border-box;
    width: 320px;
    max-width: 100%;
    padding: 6px;
    border-radius: var(--radius-card);
    background: var(--color-card);
    box-shadow: var(--shadow-card);
    color: var(--color-text);
  }

  .selected {
    outline: 2px solid var(--color-ring);
  }

  header,
  footer {
    display: flex;
    align-items: center;
    gap: 6px;
    min-width: 0;
    padding-inline: 6px;
    color: var(--color-muted);
    font-size: var(--text-label);
  }

  header {
    height: 28px;
  }

  header span,
  .title {
    overflow: hidden;
    white-space: nowrap;
    text-overflow: ellipsis;
  }

  header i {
    margin-inline-start: auto;
    width: 6px;
    height: 6px;
    border-radius: 50%;
    background: var(--color-state-running);
  }

  .picture {
    position: relative;
    display: grid;
    place-items: center;
    overflow: hidden;
    aspect-ratio: 16/10;
    border-radius: var(--radius-row);
    background: var(--color-tile);
  }

  .link .picture {
    aspect-ratio: 1.91;
  }

  .picture.video {
    aspect-ratio: 16/9;
  }

  .picture.fallback {
    height: 96px;
    aspect-ratio: auto;
  }

  .picture img {
    width: 100%;
    height: 100%;
    object-fit: cover;
    opacity: 0;
    transition: opacity var(--motion-base) var(--ease-out);
  }

  .picture img.loaded {
    opacity: 1;
  }

  .fallback-mark {
    display: grid;
    place-items: center;
    color: var(--color-faint);
  }

  .globe:not(:only-child) {
    display: none;
  }

  .play {
    position: absolute;
    display: grid;
    place-items: center;
    width: 40px;
    height: 40px;
    border: 0;
    border-radius: 50%;
    background: color-mix(in srgb, black 50%, transparent);
    color: white;
    font-size: 18px;
  }

  .needs {
    position: absolute;
    inset: auto 4px 4px;
  }

  .title {
    padding: 6px;
    color: var(--color-muted);
    font-size: 12px;
  }

  .link .title {
    display: -webkit-box;
    -webkit-line-clamp: 2;
    line-clamp: 2;
    -webkit-box-orient: vertical;
    white-space: normal;
    color: var(--color-text);
    font-size: 13px;
    font-weight: 600;
    line-height: 18px;
  }

  footer {
    font-size: 12px;
  }
</style>
