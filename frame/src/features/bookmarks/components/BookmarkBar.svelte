<script lang="ts">
  import { untrack } from "svelte";
  import { SvelteSet } from "svelte/reactivity";
  import { Bookmark02Icon, Folder01Icon, Globe02Icon } from "@hugeicons/core-free-icons";
  import { favicons } from "$domain/favicons";
  import { settle } from "$domain/operations";
  import { uiCommands } from "$domain/ui-commands";
  import * as notices from "$session/notice.svelte";
  import * as m from "$shared/i18n/messages";
  import { commands, type BookmarkView } from "$shared/ipc/bindings";
  import FavIcon from "$shared/ui/FavIcon";
  import Icon from "$shared/ui/Icon";
  import IconButton from "$shared/ui/IconButton";
  import { BookmarksSession } from "../lib/bookmarks-session.svelte";

  let { profile, onOpen }: { profile: string; onOpen: (folder: string | null) => void } = $props();
  let session = $derived(new BookmarksSession(profile));
  let bar = $state<HTMLElement>();
  let width = $state(0);
  const pending = new SvelteSet<string>();
  // Keep the full list reachable at every width, including an empty folder.
  let count = $derived(Math.max(1, Math.floor((width - 36) / 82)));

  $effect(() => {
    const current = session;
    pending.clear();
    untrack(() => void current.open(null));
    return () => current.stop();
  });

  let seen = untrack(() => uiCommands.uiCommand().seq);
  $effect(() => {
    const command = uiCommands.uiCommand();
    if (command.seq === seen) return;
    seen = command.seq;
    if (command.id === "bookmark.changed") untrack(() => void session.storeChanged());
  });

  function label(item: BookmarkView) {
    if (item.title.trim()) return item.title;
    if (item.url === null) return m.bookmarks_location();
    try {
      return new URL(item.url).hostname || m.untitled_tab();
    } catch {
      return m.untitled_tab();
    }
  }

  async function activate(item: BookmarkView, event: MouseEvent) {
    if (session.loading) return;
    if (item.url === null) {
      onOpen(item.id);
      return;
    }
    if (pending.has(item.id)) return;
    const owner = session;
    pending.add(item.id);
    const newTab = event.metaKey || event.ctrlKey || event.button === 1;
    const result = await settle(commands.browserOpenUrl(item.url, newTab));
    if (!bar?.isConnected || session !== owner) return;
    pending.delete(item.id);
    if (result.outcome === "failed" || result.outcome === "rejected")
      notices.show(m.browser_nav_failed());
  }
</script>

<nav
  bind:this={bar}
  bind:clientWidth={width}
  aria-label={m.settings_bookmarks_bar()}
  aria-busy={session.loading}
>
  <IconButton icon={Bookmark02Icon} label={m.bookmarks_all()} onclick={() => onOpen(null)} />
  {#if session.error}
    <button
      type="button"
      disabled={session.loading}
      title={m.bookmarks_unavailable()}
      onclick={() => void session.open(null)}
    >
      <span>{m.surface_retry()}</span>
    </button>
  {:else if session.empty}
    <span>{m.bookmarks_empty()}</span>
  {:else}
    {#each session.items.slice(0, count) as item (item.id)}
      {@const title = label(item)}
      <button
        type="button"
        {title}
        aria-busy={pending.has(item.id) || undefined}
        disabled={session.loading}
        onclick={(event) => void activate(item, event)}
        onauxclick={(event) => {
          if (event.button === 1) void activate(item, event);
        }}
      >
        {#if item.url === null}
          <Icon icon={Folder01Icon} size={15} />
        {:else}
          {@const mark = favicons.mark(item.icon, item.url)}
          <FavIcon
            image={mark?.image ?? null}
            tone={mark?.tone}
            size={16}
            lit
            fallback={Globe02Icon}
          />
        {/if}
        <span dir="auto">{title}</span>
      </button>
    {/each}
  {/if}
</nav>

<style>
  nav {
    display: flex;
    flex: none;
    align-items: center;
    gap: 4px;
    min-width: 0;
    height: 32px;
    color: var(--color-label-secondary);
    font-size: var(--text-label);
  }

  button {
    display: flex;
    flex: 1;
    align-items: center;
    gap: 6px;
    min-width: 0;
    max-width: 148px;
    height: 28px;
    padding-inline: 6px;
    border-radius: var(--radius-control-compact);
  }

  button:is(:hover, :focus-visible) {
    background: var(--row-hover);
    color: var(--color-text);
  }

  span {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
</style>
