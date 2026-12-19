<script lang="ts">
  import { tick } from "svelte";
  import {
    Delete02Icon,
    Globe02Icon,
    PencilEdit02Icon,
    Search01Icon,
  } from "@hugeicons/core-free-icons";
  import * as m from "$shared/i18n/messages";
  import type { BookmarkView } from "$shared/ipc/bindings";
  import { commands } from "$shared/ipc/bindings";
  import { favicons } from "$domain/favicons";
  import { keymap } from "$domain/keymap";
  import { preferences } from "$domain/preferences";
  import { surface as browserPage } from "$domain/surface";
  import { IS_MAC } from "$shared/platform";
  import { acceleratorKeys } from "$shared/lib/accelerator";
  import FavIcon from "$shared/ui/FavIcon";
  import Icon from "$shared/ui/Icon";
  import IconButton from "$shared/ui/IconButton";
  import { SvelteMap } from "svelte/reactivity";
  import { handleNativeSection } from "$features/settings";
  import { airspaceCut } from "$session/airspace.svelte";
  import {
    bookmarksChrome,
    folderItems,
    folderName,
    hostOf,
    linkItems,
  } from "../lib/chrome.svelte";
  import { bookmarksMenu } from "../lib/menu.svelte";

  const WIDTH = 312;

  let searchInput = $state<HTMLInputElement>();
  let listElement = $state<HTMLElement>();
  let viewport = $state(0);
  let wasOpen = false;
  let shownLayout = "";

  $effect(() => {
    const onResize = () => (viewport = window.innerWidth);
    viewport = window.innerWidth;
    window.addEventListener("resize", onResize);
    return () => window.removeEventListener("resize", onResize);
  });

  $effect(() => {
    if (bookmarksMenu.open && !wasOpen) {
      wasOpen = true;
      bookmarksChrome.ensure();
      void tick().then(() => {
        if (bookmarksMenu.open) searchInput?.focus();
      });
    } else if (!bookmarksMenu.open) {
      wasOpen = false;
    }
  });

  $effect(() => {
    const layout = preferences.value("ui.tab-layout");
    if (!shownLayout) shownLayout = layout;
    else if (layout !== shownLayout) {
      shownLayout = layout;
      if (bookmarksMenu.open) bookmarksMenu.close();
    }
  });

  let folders = $derived(folderItems(bookmarksChrome.items));
  let links = $derived(linkItems(bookmarksChrome.items));
  let folderLabel = (item: BookmarkView) => folderName(bookmarksChrome.items, item.parent);

  let filtered = $derived.by(() => {
    const words = bookmarksMenu.query.trim().toLocaleLowerCase().split(/\s+/u).filter(Boolean);
    return links.filter((item) => {
      if (bookmarksMenu.folder !== null && item.parent !== bookmarksMenu.folder) return false;
      if (words.length === 0) return true;
      const haystack = [item.title, item.url ?? "", folderLabel(item) ?? ""]
        .join(" ")
        .toLocaleLowerCase();
      return words.every((word) => haystack.includes(word));
    });
  });

  let groups = $derived.by(() => {
    const out: { id: string | null; title: string; items: BookmarkView[] }[] = [];
    if (bookmarksMenu.folder !== null) {
      const name =
        folderName(bookmarksChrome.items, bookmarksMenu.folder) ?? m.bookmark_save_root();
      if (filtered.length > 0) out.push({ id: bookmarksMenu.folder, title: name, items: filtered });
      return out;
    }
    const byParent = new SvelteMap<string | null, BookmarkView[]>();
    for (const item of filtered) {
      const key = item.parent;
      const known = key === null || folders.some((folder) => folder.id === key);
      const bucket = known ? key : null;
      const list = byParent.get(bucket) ?? [];
      list.push(item);
      byParent.set(bucket, list);
    }
    const root = byParent.get(null);
    if (root?.length) out.push({ id: null, title: m.bookmark_save_root(), items: root });
    for (const folder of folders) {
      const items = byParent.get(folder.id);
      if (items?.length) out.push({ id: folder.id, title: folder.title, items });
    }
    return out;
  });

  let flat = $derived(groups.flatMap((group) => group.items));

  let position = $derived.by(() => {
    const anchor = bookmarksMenu.anchor;
    const width = Math.min(WIDTH, Math.max(240, viewport - 16));
    let left = anchor ? anchor.right - width : viewport - width - 12;
    left = Math.max(8, Math.min(left, Math.max(8, viewport - width - 8)));
    const top = Math.max(8, anchor ? anchor.bottom + 6 : 90);
    const maxHeight = Math.max(180, Math.min(440, window.innerHeight - top - 12));
    return { left: `${left}px`, top: `${top}px`, width: `${width}px`, maxHeight: `${maxHeight}px` };
  });

  let addKeys = $derived.by(() => {
    const accelerator = keymap.all().find((entry) => entry.id === "bookmark.add")?.accelerator;
    if (!accelerator) return null;
    return acceleratorKeys(accelerator, IS_MAC).join(IS_MAC ? "" : "+");
  });

  function open(item: BookmarkView, newTab: boolean) {
    if (!item.url) return;
    void commands.browserOpenUrl(item.url, newTab);
    bookmarksMenu.close();
  }

  function onKeydown(event: KeyboardEvent) {
    if (!bookmarksMenu.open || event.isComposing) return;
    if (event.key === "Escape") {
      event.preventDefault();
      event.stopPropagation();
      bookmarksMenu.close();
    } else if (event.key === "ArrowDown") {
      event.preventDefault();
      if (flat.length === 0) return;
      bookmarksMenu.active = Math.min(flat.length - 1, bookmarksMenu.active + 1);
      scrollActive();
    } else if (event.key === "ArrowUp") {
      event.preventDefault();
      if (flat.length === 0) return;
      bookmarksMenu.active = Math.max(0, bookmarksMenu.active - 1);
      scrollActive();
    } else if (event.key === "Enter") {
      const item = flat[bookmarksMenu.active];
      if (!item) return;
      event.preventDefault();
      open(item, event.ctrlKey || event.metaKey);
    }
  }

  function scrollActive() {
    void tick().then(() => {
      listElement
        ?.querySelector<HTMLElement>(`[data-index="${bookmarksMenu.active}"]`)
        ?.scrollIntoView({ block: "nearest" });
    });
  }

  function onPointerDown(event: PointerEvent) {
    if (!bookmarksMenu.open) return;
    const target = event.target;
    if (!(target instanceof Element)) return;
    if (target.closest(".bookmarks-menu-panel, .bookmarks-menu-trigger")) return;
    bookmarksMenu.close();
  }

  function manage() {
    bookmarksMenu.close();
    handleNativeSection("settings.section.bookmarks");
    void browserPage.open("settings");
  }

  function indexOf(item: BookmarkView) {
    return flat.indexOf(item);
  }
</script>

<svelte:window onkeydowncapture={onKeydown} onpointerdowncapture={onPointerDown} />

{#if bookmarksMenu.open}
  <div
    class="ui-menu bookmarks-menu-panel"
    role="dialog"
    aria-label={m.bookmarks_menu_label()}
    data-airspace-key="bookmarks-menu"
    style:left={position.left}
    style:top={position.top}
    style:width={position.width}
    style:max-height={position.maxHeight}
    use:airspaceCut={{ key: "bookmarks-menu", active: bookmarksMenu.open }}
  >
    <label class="menu-search">
      <Icon icon={Search01Icon} size={14} />
      <input
        bind:this={searchInput}
        type="search"
        autocomplete="off"
        spellcheck="false"
        aria-label={m.bookmarks_menu_search()}
        placeholder={m.bookmarks_menu_search()}
        value={bookmarksMenu.query}
        oninput={(event) => {
          bookmarksMenu.query = event.currentTarget.value;
          bookmarksMenu.active = 0;
        }}
      />
    </label>
    {#if folders.length > 0}
      <div class="menu-folders" role="group" aria-label={m.bookmark_save_folder()}>
        <button
          type="button"
          class="folder-pill"
          class:active={bookmarksMenu.folder === null}
          onclick={() => {
            bookmarksMenu.folder = null;
            bookmarksMenu.active = 0;
          }}>{m.bookmarks_menu_all()}</button
        >
        {#each folders as folder (folder.id)}
          <button
            type="button"
            class="folder-pill"
            class:active={bookmarksMenu.folder === folder.id}
            onclick={() => {
              bookmarksMenu.folder = bookmarksMenu.folder === folder.id ? null : folder.id;
              bookmarksMenu.active = 0;
            }}>{folder.title}</button
          >
        {/each}
      </div>
    {/if}
    <div class="menu-list" bind:this={listElement}>
      {#if links.length === 0}
        <p class="menu-empty">
          {addKeys ? m.bookmarks_menu_empty({ keys: addKeys }) : m.bookmarks_empty_help_menu()}
        </p>
      {:else if flat.length === 0}
        <p class="menu-empty">{m.bookmarks_menu_no_matches()}</p>
      {:else}
        {#each groups as group (group.id ?? "__root__")}
          <div class="menu-group">
            <h4>{group.title}</h4>
            {#each group.items as item (item.id)}
              {@const index = indexOf(item)}
              <div class="fav-row" class:active={index === bookmarksMenu.active}>
                <button
                  type="button"
                  class="fav-open"
                  data-index={index}
                  title={item.url ?? item.title}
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
                    size={16}
                    lit
                    fallback={Globe02Icon}
                  />
                  <span class="fav-text">
                    <span class="fav-title">{item.title}</span>
                    <span class="fav-host">{hostOf(item.url ?? "")}</span>
                  </span>
                </button>
                <span class="fav-actions">
                  <IconButton
                    icon={PencilEdit02Icon}
                    label={m.bookmarks_menu_edit()}
                    size={13}
                    buttonSize={22}
                    onclick={(event) => {
                      event.stopPropagation();
                      bookmarksMenu.edit(
                        item,
                        (event.currentTarget as HTMLElement).getBoundingClientRect(),
                      );
                    }}
                  />
                  <IconButton
                    icon={Delete02Icon}
                    label={m.bookmarks_menu_remove()}
                    size={13}
                    buttonSize={22}
                    onclick={(event) => {
                      event.stopPropagation();
                      void bookmarksMenu.remove(item);
                    }}
                  />
                </span>
              </div>
            {/each}
          </div>
        {/each}
      {/if}
    </div>
    <div class="menu-foot">
      <button type="button" class="manage-link" onclick={manage}>{m.bookmarks_menu_manage()}</button
      >
    </div>
  </div>
{/if}

<style>
  .bookmarks-menu-panel {
    position: fixed;
    z-index: 60;
    display: flex;
    flex-direction: column;
    gap: 8px;
    max-width: calc(100vw - 16px);
    padding: 10px;
  }

  .menu-search {
    display: flex;
    flex: none;
    align-items: center;
    gap: 6px;
    min-height: var(--search-height);
    padding-inline: var(--control-inset);
    border-radius: var(--radius-field);
    background: var(--color-field);
    color: var(--color-faint);
  }

  .menu-search:focus-within {
    background: var(--color-field-hover);
    box-shadow: var(--shadow-field-focus);
    color: var(--color-muted);
  }

  .menu-search input {
    width: 100%;
    min-width: 0;
    border: 0;
    background: transparent;
    color: var(--color-text);
    font-size: 12px;
    outline: none;
  }

  .menu-folders {
    display: flex;
    flex: none;
    gap: 4px;
    overflow-x: auto;
    scrollbar-width: none;
  }

  .folder-pill {
    flex: none;
    max-width: 140px;
    overflow: hidden;
    padding: 4px 8px;
    border: 0;
    border-radius: var(--radius-capsule);
    background: transparent;
    color: var(--color-muted);
    font-size: 11px;
    text-overflow: ellipsis;
    white-space: nowrap;
    cursor: default;
  }

  .folder-pill:hover {
    background: var(--row-hover);
    color: var(--color-text);
  }

  .folder-pill.active {
    background: var(--row-active);
    box-shadow: var(--row-rim);
    color: var(--color-text);
  }

  .menu-list {
    flex: 1;
    min-height: 0;
    overflow-y: auto;
  }

  .menu-group h4 {
    margin: 8px 6px 4px;
    font-size: 10px;
    font-weight: 550;
    letter-spacing: 0.035em;
    color: var(--color-faint);
  }

  .fav-row {
    position: relative;
    display: flex;
    align-items: center;
    border-radius: var(--radius-row);
  }

  .fav-row:hover,
  .fav-row.active {
    background: var(--row-hover);
  }

  .fav-open {
    display: flex;
    flex: 1;
    align-items: center;
    gap: 8px;
    min-width: 0;
    padding: 6px 8px;
    border: 0;
    background: transparent;
    color: var(--color-text);
    text-align: start;
    cursor: default;
  }

  .fav-text {
    display: flex;
    flex: 1;
    flex-direction: column;
    min-width: 0;
  }

  .fav-title,
  .fav-host {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .fav-title {
    font-size: 12px;
    line-height: 16px;
  }

  .fav-host {
    font-size: 10.5px;
    line-height: 14px;
    color: var(--color-muted);
  }

  .fav-actions {
    display: none;
    flex: none;
    align-items: center;
    gap: 2px;
    padding-inline-end: 4px;
  }

  .fav-row:hover .fav-actions,
  .fav-row:focus-within .fav-actions {
    display: flex;
  }

  .menu-empty {
    margin: 18px 8px;
    font-size: 12px;
    line-height: 17px;
    color: var(--color-muted);
    text-align: center;
  }

  .menu-foot {
    display: flex;
    flex: none;
    justify-content: flex-end;
    padding-top: 6px;
    border-top: 1px solid var(--color-border);
  }

  .manage-link {
    padding: 3px 6px;
    border: 0;
    border-radius: var(--radius-row);
    background: transparent;
    color: var(--color-accent);
    font-size: 11.5px;
    cursor: default;
  }

  .manage-link:hover {
    background: var(--row-hover);
  }
</style>
