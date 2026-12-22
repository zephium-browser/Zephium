<script lang="ts">
  import { Folder01Icon, Globe02Icon, ArrowRight01Icon } from "@hugeicons/core-free-icons";
  import * as m from "$shared/i18n/messages";
  import type { BookmarkView } from "$shared/ipc/bindings";
  import { commands } from "$shared/ipc/bindings";
  import { favicons } from "$domain/favicons";
  import { keymap } from "$domain/keymap";
  import { preferences } from "$domain/preferences";
  import { IS_MAC } from "$shared/platform";
  import { acceleratorKeys } from "$shared/lib/accelerator";
  import { uiCommands } from "$domain/ui-commands";
  import FavIcon from "$shared/ui/FavIcon";
  import Icon from "$shared/ui/Icon";
  import { airspaceCut } from "$session/airspace.svelte";
  import { bookmarksChrome, folderItems, hostOf, linkItems } from "../lib/chrome.svelte";

  let folderOpen = $state<BookmarkView | null>(null);
  let folderAnchor = $state<DOMRect | null>(null);
  let viewport = $state(0);
  let menuTarget: BookmarkView | null = null;
  let shownLayout = "";
  let handledCommand = 0;

  $effect(() => {
    const onResize = () => (viewport = window.innerWidth);
    viewport = window.innerWidth;
    window.addEventListener("resize", onResize);
    return () => window.removeEventListener("resize", onResize);
  });

  $effect(() => {
    bookmarksChrome.ensure();
  });

  $effect(() => {
    const layout = preferences.value("ui.tab-layout");
    if (!shownLayout) shownLayout = layout;
    else if (layout !== shownLayout) {
      shownLayout = layout;
      closeFolder();
    }
  });

  // A folder removed elsewhere closes its popover.
  $effect(() => {
    if (folderOpen && !bookmarksChrome.items.some((item) => item.id === folderOpen?.id)) {
      closeFolder();
    }
  });

  let links = $derived(linkItems(bookmarksChrome.items));
  let folders = $derived(folderItems(bookmarksChrome.items));
  let rootLinks = $derived(links.filter((item) => item.parent === null));
  let folderLinks = $derived(
    folderOpen ? links.filter((item) => item.parent === folderOpen?.id) : [],
  );
  let addKeys = $derived.by(() => {
    const accelerator = keymap.all().find((entry) => entry.id === "bookmark.add")?.accelerator;
    if (!accelerator) return null;
    return acceleratorKeys(accelerator, IS_MAC).join(IS_MAC ? "" : "+");
  });

  let folderPosition = $derived.by(() => {
    const anchor = folderAnchor;
    const width = Math.min(288, Math.max(220, viewport - 16));
    let left = anchor ? anchor.left : 8;
    left = Math.max(8, Math.min(left, Math.max(8, viewport - width - 8)));
    const top = Math.max(8, anchor ? anchor.bottom + 4 : 110);
    const maxHeight = Math.max(160, Math.min(380, window.innerHeight - top - 12));
    return { left: `${left}px`, top: `${top}px`, width: `${width}px`, maxHeight: `${maxHeight}px` };
  });

  function open(item: BookmarkView, newTab: boolean) {
    if (!item.url) return;
    void commands.browserOpenUrl(item.url, newTab);
  }

  function wheel(event: WheelEvent) {
    const target = event.currentTarget;
    if (!(target instanceof HTMLElement) || event.ctrlKey) return;
    if (Math.abs(event.deltaY) <= Math.abs(event.deltaX)) return;
    const before = target.scrollLeft;
    target.scrollLeft += event.deltaY;
    if (target.scrollLeft !== before) event.preventDefault();
  }

  function toggleFolder(event: MouseEvent, folder: BookmarkView) {
    if (folderOpen?.id === folder.id) {
      closeFolder();
      return;
    }
    folderAnchor = (event.currentTarget as HTMLElement).getBoundingClientRect();
    folderOpen = folder;
    bookmarksChrome.ensure();
  }

  function closeFolder() {
    folderOpen = null;
    folderAnchor = null;
  }

  function openFolderMenu(event: MouseEvent, folder: BookmarkView) {
    event.preventDefault();
    menuTarget = folder;
    void commands.bookmarkMenuPopup(event.clientX, event.clientY, true).catch(() => {
      menuTarget = null;
    });
  }

  function openLinkMenu(event: MouseEvent, item: BookmarkView) {
    event.preventDefault();
    menuTarget = item;
    void commands.bookmarkMenuPopup(event.clientX, event.clientY, false).catch(() => {
      menuTarget = null;
    });
  }

  async function removeItem(item: BookmarkView) {
    const profile = bookmarksChrome.profile;
    if (!profile) return;
    try {
      await commands.bookmarkCall(profile, {
        kind: "remove",
        id: item.id,
        recursive: false,
      });
      bookmarksChrome.changed();
    } catch {
      /* a failed delete leaves the bar as it was */
    }
  }

  function runMenu(action: string) {
    const item = menuTarget;
    menuTarget = null;
    if (!item) return;
    if (action === "open") {
      if (item.url) open(item, false);
    } else if (action === "openNewTab") {
      if (item.url) open(item, true);
    } else if (action === "copyLink") {
      if (item.url) void navigator.clipboard.writeText(item.url).catch(() => {});
    } else if (action === "remove" || action === "removeFolder") {
      // Non-recursive: a non-empty folder is refused rather than wiped.
      void removeItem(item);
    }
  }

  $effect(() => {
    const command = uiCommands.uiCommand();
    if (command.seq === 0 || command.seq === handledCommand) return;
    handledCommand = command.seq;
    if (command.id.startsWith("bookmark.menu.")) runMenu(command.id.slice("bookmark.menu.".length));
  });

  function onPointerDown(event: PointerEvent) {
    if (!folderOpen) return;
    const target = event.target;
    if (!(target instanceof Element)) return;
    if (target.closest(".bookmark-folder-popover, .bookmark-bar-folder")) return;
    closeFolder();
  }

  function onKeydown(event: KeyboardEvent) {
    if (!folderOpen || event.isComposing) return;
    if (event.key === "Escape") {
      event.preventDefault();
      event.stopPropagation();
      closeFolder();
    }
  }
</script>

<svelte:window onkeydowncapture={onKeydown} onpointerdowncapture={onPointerDown} />

<div class="bookmarks-bar" role="toolbar" aria-label={m.bookmarks_bar_label()}>
  <div class="bookmarks-bar-scroll" data-tauri-drag-region="deep" onwheel={wheel}>
    {#if folders.length === 0 && rootLinks.length === 0}
      <span class="bookmarks-bar-empty"
        >{addKeys ? m.bookmarks_bar_empty({ keys: addKeys }) : m.bookmarks_empty()}</span
      >
    {:else}
      {#each folders as folder (folder.id)}
        <button
          type="button"
          class="bookmark-bar-folder"
          class:active={folderOpen?.id === folder.id}
          title={folder.title}
          onclick={(event) => toggleFolder(event, folder)}
          oncontextmenu={(event) => openFolderMenu(event, folder)}
        >
          <Icon icon={Folder01Icon} size={14} />
          <span>{folder.title}</span>
          <span class="folder-chevron" aria-hidden="true"
            ><Icon icon={ArrowRight01Icon} size={11} /></span
          >
        </button>
      {/each}
      {#each rootLinks as item (item.id)}
        <button
          type="button"
          class="bookmark-bar-link"
          title={`${item.title}\n${item.url ?? ""}`}
          onclick={(event) => open(item, event.ctrlKey || event.metaKey)}
          onauxclick={(event) => {
            if (event.button === 1) {
              event.preventDefault();
              open(item, true);
            }
          }}
          oncontextmenu={(event) => openLinkMenu(event, item)}
        >
          <FavIcon
            image={favicons.mark(item.icon, item.url)?.image ?? null}
            tone={favicons.mark(item.icon, item.url)?.tone}
            size={14}
            lit
            fallback={Globe02Icon}
          />
          <span>{item.title}</span>
        </button>
      {/each}
    {/if}
  </div>
</div>

{#if folderOpen}
  <div
    class="ui-menu bookmark-folder-popover"
    role="dialog"
    aria-label={folderOpen.title}
    data-airspace-key="bookmarks-folder"
    style:left={folderPosition.left}
    style:top={folderPosition.top}
    style:width={folderPosition.width}
    style:max-height={folderPosition.maxHeight}
    use:airspaceCut={{ key: "bookmarks-folder", active: folderOpen !== null }}
  >
    <h4>{folderOpen.title}</h4>
    <div class="folder-list">
      {#if folderLinks.length === 0}
        <p class="folder-empty">{m.bookmarks_folder_empty()}</p>
      {:else}
        {#each folderLinks as item (item.id)}
          <button
            type="button"
            class="folder-row"
            title={item.url ?? item.title}
            onclick={(event) => {
              open(item, event.ctrlKey || event.metaKey);
              closeFolder();
            }}
            onauxclick={(event) => {
              if (event.button === 1) {
                event.preventDefault();
                open(item, true);
                closeFolder();
              }
            }}
            oncontextmenu={(event) => openLinkMenu(event, item)}
          >
            <FavIcon
              image={favicons.mark(item.icon, item.url)?.image ?? null}
              tone={favicons.mark(item.icon, item.url)?.tone}
              size={15}
              lit
              fallback={Globe02Icon}
            />
            <span class="folder-row-text">
              <span class="folder-row-title">{item.title}</span>
              <span class="folder-row-host">{hostOf(item.url ?? "")}</span>
            </span>
          </button>
        {/each}
      {/if}
    </div>
  </div>
{/if}

<style>
  .bookmarks-bar {
    flex: none;
    height: 28px;
    min-width: 0;
    border-top: 0.5px solid var(--color-border);
  }

  .bookmarks-bar-scroll {
    display: flex;
    align-items: center;
    gap: 4px;
    height: 100%;
    padding-inline: 8px;
    overflow: auto hidden;
    scrollbar-width: none;
  }

  .bookmarks-bar-scroll::-webkit-scrollbar {
    display: none;
  }

  .bookmarks-bar-empty {
    overflow: hidden;
    font-size: 11.5px;
    color: var(--color-faint);
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .bookmark-bar-link,
  .bookmark-bar-folder {
    display: flex;
    flex: none;
    align-items: center;
    gap: 5px;
    max-width: 168px;
    height: 22px;
    padding-inline: 6px;
    border: 0;
    border-radius: var(--radius-inset);
    background: transparent;
    color: var(--color-muted);
    font-size: 11.5px;
    cursor: default;
  }

  .bookmark-bar-link > span:last-child,
  .bookmark-bar-folder > span:not(.folder-chevron) {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .bookmark-bar-link:hover,
  .bookmark-bar-folder:hover,
  .bookmark-bar-folder.active {
    background: var(--row-hover);
    color: var(--color-text);
  }

  .folder-chevron {
    display: inline-flex;
    color: var(--color-faint);
  }

  .bookmark-folder-popover {
    position: fixed;
    z-index: 60;
    display: flex;
    flex-direction: column;
    gap: 4px;
    max-width: calc(100vw - 16px);
    padding: 8px;
  }

  .bookmark-folder-popover h4 {
    margin: 2px 6px 4px;
    font-size: 10px;
    font-weight: 550;
    letter-spacing: 0.035em;
    color: var(--color-faint);
  }

  .folder-list {
    display: flex;
    flex: 1;
    flex-direction: column;
    min-height: 0;
    overflow-y: auto;
  }

  .folder-row {
    display: flex;
    align-items: center;
    gap: 8px;
    min-width: 0;
    padding: 6px 8px;
    border: 0;
    border-radius: var(--radius-row);
    background: transparent;
    color: var(--color-text);
    text-align: start;
    cursor: default;
  }

  .folder-row:hover {
    background: var(--row-hover);
  }

  .folder-row-text {
    display: flex;
    flex: 1;
    flex-direction: column;
    min-width: 0;
  }

  .folder-row-title,
  .folder-row-host {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .folder-row-title {
    font-size: 12px;
    line-height: 16px;
  }

  .folder-row-host {
    font-size: 10.5px;
    line-height: 14px;
    color: var(--color-muted);
  }

  .folder-empty {
    margin: 14px 8px;
    font-size: 12px;
    color: var(--color-muted);
    text-align: center;
  }
</style>
