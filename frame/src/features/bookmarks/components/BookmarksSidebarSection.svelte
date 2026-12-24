<script lang="ts">
  import { ArrowDown01Icon, ArrowRight01Icon, Globe02Icon } from "@hugeicons/core-free-icons";
  import * as m from "$shared/i18n/messages";
  import type { BookmarkView } from "$shared/ipc/bindings";
  import { commands } from "$shared/ipc/bindings";
  import { favicons } from "$domain/favicons";
  import FavIcon from "$shared/ui/FavIcon";
  import Icon from "$shared/ui/Icon";
  import { bookmarksChrome, folderItems, hostOf, linkItems } from "../lib/chrome.svelte";

  let expanded = $state(true);
  let folder = $state<string | null>(null);

  $effect(() => {
    bookmarksChrome.ensure();
  });

  let links = $derived(linkItems(bookmarksChrome.items));
  let folders = $derived(folderItems(bookmarksChrome.items));
  let shown = $derived(
    folder === null
      ? links.filter((item) => item.parent === null)
      : links.filter((item) => item.parent === folder),
  );

  $effect(() => {
    if (folder !== null && !folders.some((item) => item.id === folder)) folder = null;
  });

  function open(item: BookmarkView, newTab: boolean) {
    if (item.url) void commands.browserOpenUrl(item.url, newTab);
  }
</script>

{#if links.length > 0 || folders.length > 0}
  <section class="sidebar-favorites" aria-label={m.bookmarks_sidebar_title()}>
    <button
      type="button"
      class="favorites-head"
      aria-expanded={expanded}
      onclick={() => (expanded = !expanded)}
    >
      <Icon icon={expanded ? ArrowDown01Icon : ArrowRight01Icon} size={12} />
      <span>{m.bookmarks_sidebar_title()}</span>
      <span class="favorites-count">{links.length}</span>
    </button>
    {#if expanded}
      {#if folders.length > 0}
        <div class="favorites-folders">
          {#each folders as item (item.id)}
            <button
              type="button"
              class="favorites-pill"
              class:active={folder === item.id}
              title={item.title}
              onclick={() => (folder = folder === item.id ? null : item.id)}>{item.title}</button
            >
          {/each}
        </div>
      {/if}
      <div class="favorites-list">
        {#each shown as item (item.id)}
          <button
            type="button"
            class="favorites-row"
            title={`${item.title}\n${item.url ?? ""}`}
            onclick={(event) => open(item, event.ctrlKey || event.metaKey)}
            onauxclick={(event) => {
              if (event.button === 1) {
                event.preventDefault();
                open(item, true);
              }
            }}
          >
            <FavIcon
              image={favicons.mark(item.icon, item.url)?.image ?? null}
              tone={favicons.mark(item.icon, item.url)?.tone}
              size={14}
              lit
              fallback={Globe02Icon}
            />
            <span class="favorites-text">
              <span class="favorites-title">{item.title}</span>
              <span class="favorites-host">{hostOf(item.url ?? "")}</span>
            </span>
          </button>
        {/each}
      </div>
    {/if}
  </section>
{/if}

<style>
  .sidebar-favorites {
    display: flex;
    flex: none;
    flex-direction: column;
    gap: 4px;
    min-width: 0;
    padding: 4px 6px 6px;
    border-top: 0.5px solid var(--color-border);
  }

  .favorites-head {
    display: flex;
    align-items: center;
    gap: 6px;
    padding: 4px 6px;
    border: 0;
    border-radius: var(--radius-row);
    background: transparent;
    color: var(--color-muted);
    font-size: 11px;
    font-weight: 550;
    cursor: default;
  }

  .favorites-head:hover {
    background: var(--row-hover);
    color: var(--color-text);
  }

  .favorites-count {
    margin-inline-start: auto;
    color: var(--color-faint);
    font-weight: 450;
  }

  .favorites-folders {
    display: flex;
    gap: 4px;
    overflow-x: auto;
    scrollbar-width: none;
  }

  .favorites-pill {
    flex: none;
    max-width: 120px;
    overflow: hidden;
    padding: 3px 7px;
    border: 0;
    border-radius: var(--radius-capsule);
    background: transparent;
    color: var(--color-muted);
    font-size: 11px;
    text-overflow: ellipsis;
    white-space: nowrap;
    cursor: default;
  }

  .favorites-pill:hover {
    background: var(--row-hover);
    color: var(--color-text);
  }

  .favorites-pill.active {
    background: var(--row-active);
    box-shadow: var(--row-rim);
    color: var(--color-text);
  }

  .favorites-list {
    display: flex;
    flex-direction: column;
    max-height: 148px;
    overflow-y: auto;
  }

  .favorites-row {
    display: flex;
    align-items: center;
    gap: 8px;
    min-width: 0;
    padding: 5px 7px;
    border: 0;
    border-radius: var(--radius-row);
    background: transparent;
    color: var(--color-text);
    text-align: start;
    cursor: default;
  }

  .favorites-row:hover {
    background: var(--row-hover);
  }

  .favorites-text {
    display: flex;
    flex: 1;
    flex-direction: column;
    min-width: 0;
  }

  .favorites-title,
  .favorites-host {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .favorites-title {
    font-size: 12px;
    line-height: 16px;
  }

  .favorites-host {
    font-size: 10.5px;
    line-height: 14px;
    color: var(--color-muted);
  }
</style>
