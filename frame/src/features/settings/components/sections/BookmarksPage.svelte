<script lang="ts">
  import { tick } from "svelte";
  import {
    Delete02Icon,
    Folder01Icon,
    FolderAddIcon,
    Globe02Icon,
    PencilEdit02Icon,
    Search01Icon,
    Add01Icon,
  } from "@hugeicons/core-free-icons";
  import * as m from "$shared/i18n/messages";
  import type { BookmarkError, BookmarkView } from "$shared/ipc/bindings";
  import { commands } from "$shared/ipc/bindings";
  import { favicons } from "$domain/favicons";
  import { tabs } from "$domain/tabs";
  import { uiCommands } from "$domain/ui-commands";
  import FavIcon from "$shared/ui/FavIcon";
  import Icon from "$shared/ui/Icon";
  import IconButton from "$shared/ui/IconButton";
  import Button from "$shared/ui/Button";
  import { bookmarksChrome } from "$features/bookmarks";

  function hostOf(url: string) {
    try {
      return new URL(url).host.replace(/^www\./u, "");
    } catch {
      return url;
    }
  }

  const APPEND = 0xffff_ffff;

  let items = $state.raw<BookmarkView[]>([]);
  let loading = $state(false);
  let error = $state<BookmarkError | null>(null);
  let query = $state("");
  let folderFilter = $state<string | null>(null);

  let adding = $state(false);
  let newTitle = $state("");
  let newUrl = $state("");
  let newFolder = $state("__root__");
  let addError = $state(false);

  let addingFolder = $state(false);
  let folderName = $state("");
  let folderError = $state(false);

  let editingId = $state<string | null>(null);
  let editTitle = $state("");
  let editUrl = $state("");
  let editFolder = $state("__root__");
  let editError = $state(false);
  let confirming = $state<string | null>(null);
  let handledCommand = 0;
  let loadSeq = 0;

  let profile = $derived(tabs.profile()?.id ?? null);
  let writable = $derived(profile !== null && tabs.profile()?.kind !== "incognito");

  async function load() {
    const target = profile;
    if (!target || !writable) {
      items = [];
      return;
    }
    const seq = ++loadSeq;
    loading = true;
    try {
      const response = await commands.bookmarkCall(target, { kind: "all" });
      if (seq !== loadSeq || target !== profile) return;
      if (response.kind === "results") {
        items = response.items;
        error = null;
      } else if (response.kind === "error") {
        error = response.error;
      }
    } catch {
      if (seq === loadSeq) error = "unavailable";
    } finally {
      if (seq === loadSeq) loading = false;
    }
  }

  $effect(() => {
    void profile;
    void writable;
    void load();
  });

  $effect(() => {
    const command = uiCommands.uiCommand();
    if (command.seq === 0 || command.seq === handledCommand) return;
    handledCommand = command.seq;
    if (command.id === "bookmarks.changed") void load();
  });

  let folders = $derived(items.filter((item) => item.url === null));
  let links = $derived(items.filter((item) => item.url !== null));
  let filtered = $derived.by(() => {
    const words = query.trim().toLocaleLowerCase().split(/\s+/u).filter(Boolean);
    return links.filter((item) => {
      if (folderFilter !== null && item.parent !== folderFilter) return false;
      if (words.length === 0) return true;
      const folder =
        item.parent === null
          ? ""
          : (folders.find((candidate) => candidate.id === item.parent)?.title ?? "");
      const haystack = [item.title, item.url ?? "", folder].join(" ").toLocaleLowerCase();
      return words.every((word) => haystack.includes(word));
    });
  });

  function notifyChanged() {
    bookmarksChrome.changed();
    void load();
  }

  function open(item: BookmarkView, newTab: boolean) {
    if (item.url) void commands.browserOpenUrl(item.url, newTab);
  }

  async function addLink(event: SubmitEvent) {
    event.preventDefault();
    const target = profile;
    if (!target || !writable) return;
    const title = newTitle.trim();
    const url = newUrl.trim();
    if (!url) {
      addError = true;
      return;
    }
    try {
      const response = await commands.bookmarkCall(target, {
        kind: "add_link",
        parent: newFolder === "__root__" ? null : newFolder,
        title,
        url,
      });
      if (response.kind === "error") {
        addError = true;
        return;
      }
      addError = false;
      newTitle = "";
      newUrl = "";
      adding = false;
      notifyChanged();
    } catch {
      addError = true;
    }
  }

  async function addFolder(event: SubmitEvent) {
    event.preventDefault();
    const target = profile;
    if (!target || !writable) return;
    const name = folderName.trim();
    if (!name) {
      folderError = true;
      return;
    }
    try {
      const response = await commands.bookmarkCall(target, {
        kind: "add_folder",
        parent: null,
        title: name,
      });
      if (response.kind === "error") {
        folderError = true;
        return;
      }
      folderError = false;
      folderName = "";
      addingFolder = false;
      notifyChanged();
    } catch {
      folderError = true;
    }
  }

  function startEdit(item: BookmarkView) {
    confirming = null;
    editingId = item.id;
    editTitle = item.title;
    editUrl = item.url ?? "";
    editFolder = item.parent ?? "__root__";
    editError = false;
  }

  async function saveEdit(item: BookmarkView) {
    const target = profile;
    if (!target || !writable) return;
    const title = editTitle.trim();
    if (!title) {
      editError = true;
      return;
    }
    try {
      const updated = await commands.bookmarkCall(target, {
        kind: "update",
        id: item.id,
        title,
        url: item.url === null ? null : editUrl.trim() ? editUrl.trim() : null,
      });
      if (updated.kind === "error") {
        editError = true;
        return;
      }
      if (item.url !== null) {
        const nextFolder = editFolder === "__root__" ? null : editFolder;
        if (nextFolder !== item.parent) {
          const moved = await commands.bookmarkCall(target, {
            kind: "move",
            id: item.id,
            parent: nextFolder,
            index: APPEND,
          });
          if (moved.kind === "error") {
            editError = true;
            return;
          }
        }
      }
      editingId = null;
      notifyChanged();
    } catch {
      editError = true;
    }
  }

  async function removeItem(item: BookmarkView, recursive: boolean) {
    const target = profile;
    if (!target || !writable) return;
    confirming = null;
    try {
      await commands.bookmarkCall(target, { kind: "remove", id: item.id, recursive });
      if (editingId === item.id) editingId = null;
      notifyChanged();
    } catch {
      /* leave the row as it was */
    }
  }

  function requestRemove(item: BookmarkView) {
    if (item.url === null && item.children > 0) {
      confirming = item.id;
      return;
    }
    void removeItem(item, false);
  }

  async function focusAdd() {
    adding = true;
    await tick();
  }
</script>

<div class="bookmarks-page">
  {#if !writable}
    <p class="bookmarks-note">{m.bookmarks_unavailable()}</p>
  {:else}
    <div class="bookmarks-tools">
      <label class="bookmarks-search">
        <Icon icon={Search01Icon} size={14} />
        <input
          type="search"
          autocomplete="off"
          spellcheck="false"
          aria-label={m.bookmarks_search()}
          placeholder={m.bookmarks_search()}
          bind:value={query}
        />
      </label>
      <select
        class="bookmarks-select"
        aria-label={m.bookmarks_location()}
        value={folderFilter ?? "__all__"}
        onchange={(event) =>
          (folderFilter =
            event.currentTarget.value === "__all__" ? null : event.currentTarget.value)}
      >
        <option value="__all__">{m.bookmarks_page_filter_all()}</option>
        {#each folders as folder (folder.id)}
          <option value={folder.id}>{folder.title}</option>
        {/each}
      </select>
      <Button size="compact" variant="secondary" onclick={() => void focusAdd()}
        ><Icon icon={Add01Icon} size={14} />{m.bookmarks_page_add()}</Button
      >
      <Button size="compact" variant="ghost" onclick={() => (addingFolder = !addingFolder)}
        ><Icon icon={FolderAddIcon} size={14} />{m.bookmarks_page_add_folder()}</Button
      >
    </div>

    {#if adding}
      <form class="bookmarks-form" onsubmit={addLink}>
        <input
          class="bookmarks-input"
          type="text"
          autocomplete="off"
          spellcheck="false"
          placeholder={m.bookmarks_page_name_placeholder()}
          bind:value={newTitle}
        />
        <input
          class="bookmarks-input"
          type="text"
          autocomplete="off"
          spellcheck="false"
          placeholder={m.bookmarks_page_url_placeholder()}
          bind:value={newUrl}
        />
        <select class="bookmarks-select" bind:value={newFolder}>
          <option value="__root__">{m.bookmark_save_root()}</option>
          {#each folders as folder (folder.id)}
            <option value={folder.id}>{folder.title}</option>
          {/each}
        </select>
        <Button type="submit" size="compact" variant="primary">{m.bookmarks_page_save()}</Button>
        <Button size="compact" variant="ghost" onclick={() => (adding = false)}
          >{m.bookmarks_page_cancel()}</Button
        >
        {#if addError}<span class="bookmarks-error" role="alert">{m.bookmark_save_failed()}</span
          >{/if}
      </form>
    {/if}

    {#if addingFolder}
      <form class="bookmarks-form" onsubmit={addFolder}>
        <input
          class="bookmarks-input"
          type="text"
          autocomplete="off"
          spellcheck="false"
          placeholder={m.bookmarks_page_folder_name_placeholder()}
          bind:value={folderName}
        />
        <Button type="submit" size="compact" variant="primary">{m.bookmarks_page_save()}</Button>
        <Button size="compact" variant="ghost" onclick={() => (addingFolder = false)}
          >{m.bookmarks_page_cancel()}</Button
        >
        {#if folderError}<span class="bookmarks-error" role="alert">{m.bookmark_save_failed()}</span
          >{/if}
      </form>
    {/if}

    {#if error}
      <p class="bookmarks-note" role="alert">{m.bookmarks_unavailable()}</p>
    {/if}

    <div class="bookmarks-list" aria-busy={loading}>
      {#if !loading && filtered.length === 0 && query.trim() !== ""}
        <p class="bookmarks-note">{m.bookmarks_no_matches()}</p>
      {:else if !loading && filtered.length === 0 && links.length === 0}
        <p class="bookmarks-note">{m.bookmarks_empty_help_menu()}</p>
      {:else}
        {#each filtered as item (item.id)}
          <div class="bookmarks-row" data-bookmark-id={item.id}>
            {#if editingId === item.id}
              <div class="bookmarks-edit">
                <input
                  class="bookmarks-input"
                  type="text"
                  autocomplete="off"
                  spellcheck="false"
                  aria-label={m.bookmark_save_name()}
                  placeholder={m.bookmarks_page_name_placeholder()}
                  bind:value={editTitle}
                />
                {#if item.url !== null}
                  <input
                    class="bookmarks-input"
                    type="text"
                    autocomplete="off"
                    spellcheck="false"
                    aria-label={m.bookmark_save_url()}
                    placeholder={m.bookmarks_page_url_placeholder()}
                    bind:value={editUrl}
                  />
                  <select
                    class="bookmarks-select"
                    aria-label={m.bookmark_save_folder()}
                    bind:value={editFolder}
                  >
                    <option value="__root__">{m.bookmark_save_root()}</option>
                    {#each folders as folder (folder.id)}
                      <option value={folder.id}>{folder.title}</option>
                    {/each}
                  </select>
                {/if}
                <Button size="compact" variant="primary" onclick={() => void saveEdit(item)}
                  >{m.bookmarks_page_save()}</Button
                >
                <Button size="compact" variant="ghost" onclick={() => (editingId = null)}
                  >{m.bookmarks_page_cancel()}</Button
                >
                {#if editError}<span class="bookmarks-error" role="alert"
                    >{m.bookmark_save_failed()}</span
                  >{/if}
              </div>
            {:else}
              <span class="bookmarks-glyph">
                {#if item.url === null}
                  <Icon icon={Folder01Icon} size={16} />
                {:else}
                  <FavIcon
                    image={favicons.mark(item.icon, item.url)?.image ?? null}
                    tone={favicons.mark(item.icon, item.url)?.tone}
                    size={16}
                    lit
                    fallback={Globe02Icon}
                  />
                {/if}
              </span>
              <span class="bookmarks-text">
                {#if item.url === null}
                  <span class="bookmarks-title">{item.title}</span>
                  <span class="bookmarks-detail"
                    >{m.bookmarks_folder_count({ count: item.children })}</span
                  >
                {:else}
                  <button
                    type="button"
                    class="bookmarks-title bookmarks-open"
                    title={item.url}
                    onclick={(event) => open(item, event.ctrlKey || event.metaKey)}
                    >{item.title}</button
                  >
                  <span class="bookmarks-detail">{hostOf(item.url)}</span>
                {/if}
              </span>
              <span class="bookmarks-actions">
                {#if item.url !== null}
                  <Button size="compact" variant="ghost" onclick={() => open(item, false)}
                    >{m.bookmarks_page_open()}</Button
                  >
                  <Button size="compact" variant="ghost" onclick={() => open(item, true)}
                    >{m.bookmarks_page_open_new_tab()}</Button
                  >
                {/if}
                <IconButton
                  icon={PencilEdit02Icon}
                  label={m.bookmarks_page_edit()}
                  size={14}
                  buttonSize={24}
                  onclick={() => startEdit(item)}
                />
                <IconButton
                  icon={Delete02Icon}
                  label={m.bookmarks_remove()}
                  size={14}
                  buttonSize={24}
                  onclick={() => requestRemove(item)}
                />
              </span>
              {#if confirming === item.id}
                <span class="bookmarks-confirm" role="group">
                  <span>{m.bookmarks_page_delete_folder_confirm({ count: item.children })}</span>
                  <Button size="compact" variant="ghost" onclick={() => (confirming = null)}
                    >{m.bookmarks_page_cancel()}</Button
                  >
                  <Button
                    size="compact"
                    variant="danger"
                    onclick={() => void removeItem(item, true)}
                    >{item.children === 1
                      ? m.bookmarks_delete_items_one()
                      : m.bookmarks_delete_items({ count: item.children })}</Button
                  >
                </span>
              {/if}
            {/if}
          </div>
        {/each}
      {/if}
    </div>
  {/if}
</div>

<style>
  .bookmarks-page {
    display: flex;
    flex-direction: column;
    gap: 12px;
    min-width: 0;
  }

  .bookmarks-tools {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 8px;
  }

  .bookmarks-search {
    display: flex;
    flex: 1 1 180px;
    align-items: center;
    gap: 6px;
    min-width: 140px;
    min-height: var(--search-height);
    padding-inline: var(--control-inset);
    border-radius: var(--radius-field);
    background: var(--color-field);
    color: var(--color-faint);
  }

  .bookmarks-search:focus-within {
    background: var(--color-field-hover);
    box-shadow: var(--shadow-field-focus);
    color: var(--color-muted);
  }

  .bookmarks-search input {
    flex: 1;
    min-width: 0;
    border: 0;
    background: transparent;
    color: var(--color-text);
    font-size: var(--text-body);
    outline: none;
  }

  .bookmarks-select,
  .bookmarks-input {
    min-height: var(--field-height);
    padding-inline: var(--control-inset);
    border: 0;
    border-radius: var(--radius-field);
    background: var(--color-field);
    color: var(--color-text);
    font-size: var(--text-body);
    outline: none;
  }

  .bookmarks-select {
    max-width: 190px;
  }

  .bookmarks-input {
    flex: 1 1 160px;
    min-width: 120px;
  }

  .bookmarks-input:focus,
  .bookmarks-select:focus {
    background: var(--color-field-hover);
    box-shadow: var(--shadow-field-focus);
  }

  .bookmarks-form,
  .bookmarks-edit {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 6px;
  }

  .bookmarks-list {
    display: flex;
    flex-direction: column;
    gap: 2px;
  }

  .bookmarks-row {
    position: relative;
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 9px;
    min-height: 38px;
    padding: 4px 6px;
    border-radius: var(--radius-row);
  }

  .bookmarks-row:hover {
    background: var(--row-hover);
  }

  .bookmarks-glyph {
    display: inline-flex;
    flex: none;
    align-items: center;
    justify-content: center;
    width: 20px;
    color: var(--color-muted);
  }

  .bookmarks-text {
    display: flex;
    flex: 1;
    flex-direction: column;
    min-width: 0;
  }

  .bookmarks-title,
  .bookmarks-detail {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .bookmarks-title {
    color: var(--color-text);
    font-size: var(--text-body);
    text-align: start;
  }

  .bookmarks-open {
    padding: 0;
    border: 0;
    background: transparent;
    cursor: default;
  }

  .bookmarks-open:hover {
    text-decoration: underline;
  }

  .bookmarks-detail {
    color: var(--color-muted);
    font-size: 11.5px;
  }

  .bookmarks-actions {
    display: flex;
    flex: none;
    align-items: center;
    gap: 2px;
  }

  .bookmarks-confirm {
    display: flex;
    flex: 1 1 100%;
    align-items: center;
    justify-content: flex-end;
    gap: 6px;
    font-size: 11.5px;
    color: var(--color-muted);
  }

  .bookmarks-note {
    margin: 12px 4px;
    color: var(--color-muted);
    font-size: var(--text-body);
    text-align: center;
  }

  .bookmarks-error {
    flex: 1 1 100%;
    color: var(--color-danger);
    font-size: 11.5px;
  }
</style>
