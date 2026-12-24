<script lang="ts">
  import { tick } from "svelte";
  import * as m from "$shared/i18n/messages";
  import Button from "$shared/ui/Button";
  import { preferences } from "$domain/preferences";
  import { airspaceCut } from "$session/airspace.svelte";
  import { bookmarksChrome, folderItems } from "../lib/chrome.svelte";
  import { bookmarkSave } from "../lib/save.svelte";

  const WIDTH = 304;

  let titleInput = $state<HTMLInputElement>();
  let viewport = $state(0);
  let focusedFor = "";
  let shownLayout = "";

  $effect(() => {
    const onResize = () => (viewport = window.innerWidth);
    viewport = window.innerWidth;
    window.addEventListener("resize", onResize);
    return () => window.removeEventListener("resize", onResize);
  });

  $effect(() => {
    if (!bookmarkSave.open) return;
    bookmarksChrome.ensure();
  });

  // A live layout switch moves the star; the popover closes rather than
  // floating over the wrong chrome.
  $effect(() => {
    const layout = preferences.value("ui.tab-layout");
    if (!shownLayout) shownLayout = layout;
    else if (layout !== shownLayout) {
      shownLayout = layout;
      if (bookmarkSave.open) bookmarkSave.close();
    }
  });

  $effect(() => {
    if (!bookmarkSave.open || bookmarkSave.busy) return;
    const key = `${bookmarkSave.bookmarkId ?? ""}:${bookmarkSave.page?.url ?? ""}`;
    if (focusedFor === key) return;
    focusedFor = key;
    void tick().then(() => {
      if (bookmarkSave.open && titleInput) {
        titleInput.focus();
        titleInput.select();
      }
    });
  });

  let folders = $derived(folderItems(bookmarksChrome.items));
  let selected = $derived(
    bookmarkSave.creatingFolder ? "__new__" : (bookmarkSave.folder ?? "__root__"),
  );
  let position = $derived.by(() => {
    const anchor = bookmarkSave.anchor;
    const width = Math.min(WIDTH, Math.max(0, viewport - 16));
    const rawLeft = anchor ? anchor.left + anchor.width / 2 - width / 2 : viewport / 2 - width / 2;
    const left = Math.max(8, Math.min(rawLeft, Math.max(8, viewport - width - 8)));
    const top = anchor ? Math.min(anchor.bottom + 6, window.innerHeight - 120) : 90;
    return { left: `${left}px`, top: `${Math.max(8, top)}px`, width: `${width}px` };
  });

  function onKeydown(event: KeyboardEvent) {
    if (!bookmarkSave.open || event.isComposing) return;
    if (event.key === "Escape") {
      event.preventDefault();
      event.stopPropagation();
      bookmarkSave.close();
    }
  }

  function onPointerDown(event: PointerEvent) {
    if (!bookmarkSave.open) return;
    const target = event.target;
    if (!(target instanceof Element)) return;
    if (target.closest(".bookmark-save-popover, .bookmark-star")) return;
    bookmarkSave.close();
  }

  function chooseFolder(event: Event) {
    const value = (event.currentTarget as HTMLSelectElement).value;
    if (value === "__new__") {
      bookmarkSave.creatingFolder = true;
      return;
    }
    bookmarkSave.creatingFolder = false;
    bookmarkSave.folder = value === "__root__" ? null : value;
  }

  function submit(event: SubmitEvent) {
    event.preventDefault();
    void bookmarkSave.save();
  }
</script>

<svelte:window onkeydowncapture={onKeydown} onpointerdowncapture={onPointerDown} />

{#if bookmarkSave.open}
  <div
    class="ui-menu bookmark-save-popover"
    role="dialog"
    aria-label={bookmarkSave.bookmarkId
      ? m.bookmark_save_title_edit()
      : m.bookmark_save_title_add()}
    data-airspace-key="bookmarks-save"
    style:left={position.left}
    style:top={position.top}
    style:width={position.width}
    use:airspaceCut={{ key: "bookmarks-save", active: bookmarkSave.open }}
  >
    <form class="save-form" onsubmit={submit}>
      <h3>
        {bookmarkSave.bookmarkId ? m.bookmark_save_title_edit() : m.bookmark_save_title_add()}
      </h3>
      <label class="save-field">
        <span>{m.bookmark_save_name()}</span>
        <input
          bind:this={titleInput}
          class="save-input"
          type="text"
          autocomplete="off"
          spellcheck="false"
          placeholder={m.bookmark_save_name()}
          bind:value={bookmarkSave.title}
        />
      </label>
      <label class="save-field">
        <span>{m.bookmark_save_url()}</span>
        <input
          class="save-input"
          type="text"
          autocomplete="off"
          spellcheck="false"
          placeholder={m.bookmarks_page_url_placeholder()}
          bind:value={bookmarkSave.url}
        />
      </label>
      <label class="save-field">
        <span>{m.bookmark_save_folder()}</span>
        <select class="save-input save-select" value={selected} onchange={chooseFolder}>
          <option value="__root__">{m.bookmark_save_root()}</option>
          {#each folders as folder (folder.id)}
            <option value={folder.id}>{folder.title}</option>
          {/each}
          <option value="__new__">{m.bookmark_save_new_folder()}</option>
        </select>
      </label>
      {#if bookmarkSave.creatingFolder}
        <label class="save-field">
          <span>{m.bookmark_save_new_folder()}</span>
          <input
            class="save-input"
            type="text"
            autocomplete="off"
            spellcheck="false"
            placeholder={m.bookmark_save_new_folder_placeholder()}
            bind:value={bookmarkSave.newFolderName}
          />
        </label>
      {/if}
      {#if bookmarkSave.error}
        <p class="save-error" role="alert">{m.bookmark_save_failed()}</p>
      {/if}
      <div class="save-actions">
        {#if bookmarkSave.bookmarkId}
          <Button
            variant="ghost"
            size="compact"
            disabled={bookmarkSave.busy}
            onclick={() => void bookmarkSave.remove()}>{m.bookmark_save_remove()}</Button
          >
        {/if}
        <span class="save-spacer"></span>
        <Button
          variant="primary"
          size="compact"
          disabled={bookmarkSave.busy}
          onclick={() => void bookmarkSave.save()}
          >{bookmarkSave.busy ? m.bookmark_save_save() : m.bookmark_save_done()}</Button
        >
      </div>
    </form>
  </div>
{/if}

<style>
  .bookmark-save-popover {
    position: fixed;
    z-index: 60;
    max-width: calc(100vw - 16px);
    padding: 12px;
  }

  .save-form {
    display: flex;
    flex-direction: column;
    gap: 9px;
    min-width: 0;
  }

  h3 {
    margin: 0 0 2px;
    font-size: 13px;
    font-weight: 600;
    color: var(--color-text);
  }

  .save-field {
    display: flex;
    flex-direction: column;
    gap: 4px;
    min-width: 0;
    font-size: 11px;
    color: var(--color-muted);
  }

  .save-input {
    width: 100%;
    min-width: 0;
    height: var(--field-height);
    padding-inline: var(--control-inset);
    border: 0;
    border-radius: var(--radius-field);
    background: var(--color-field);
    color: var(--color-text);
    font-size: 12px;
    outline: none;
  }

  .save-input:focus {
    background: var(--color-field-hover);
    box-shadow: var(--shadow-field-focus);
  }

  .save-select {
    appearance: auto;
    cursor: default;
  }

  .save-error {
    margin: 0;
    font-size: 11px;
    color: var(--color-danger);
  }

  .save-actions {
    display: flex;
    align-items: center;
    gap: 6px;
    margin-top: 2px;
  }

  .save-spacer {
    flex: 1;
  }
</style>
