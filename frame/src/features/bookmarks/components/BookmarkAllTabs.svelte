<script lang="ts">
  import { SvelteSet } from "svelte/reactivity";
  import type { BookmarkResponse, TabView } from "$shared/ipc/bindings";
  import { commands } from "$shared/ipc/bindings";
  import { tabs as browserTabs } from "$domain/tabs";
  import { holdChromeModal } from "$domain/surface";
  import Button from "$shared/ui/Button";
  import * as m from "$shared/i18n/messages";
  import { bookmarkableTabs, saveBookmarkFolder } from "../lib/bookmark-all-tabs";

  let { request }: { request: number } = $props();
  let open = $state(false);
  let loading = $state(false);
  let saving = $state(false);
  let problem = $state<"load" | "save" | null>(null);
  let folderName = $state("");
  let selectedParent = $state("");
  let folders = $state<Array<{ id: string; title: string; depth: number }>>([]);
  let profile = $state<string | null>(null);
  let pages = $state<Array<Pick<TabView, "title" | "url" | "content">>>([]);
  let dialog: HTMLDialogElement | undefined = $state();
  let nameInput: HTMLInputElement | undefined = $state();
  let opener: HTMLElement | null = null;
  let observedRequest = 0;

  $effect(() => {
    if (open) return holdChromeModal();
  });

  $effect(() => {
    const element = dialog;
    if (!element) return;
    if (open && !element.open) {
      opener = document.activeElement instanceof HTMLElement ? document.activeElement : null;
      element.showModal();
      nameInput?.focus();
      nameInput?.select();
    } else if (!open && element.open) {
      element.close();
    }
  });

  $effect(() => {
    const next = request;
    if (next === observedRequest) return;
    observedRequest = next;
    void start();
  });

  async function readFolders(owner: string) {
    const result: Array<{ id: string; title: string; depth: number }> = [];
    const seen = new SvelteSet<string>();
    async function visit(parent: string | null, depth: number): Promise<boolean> {
      let response: BookmarkResponse;
      try {
        response = await commands.bookmarkCall(owner, { kind: "list", folder: parent });
      } catch {
        return false;
      }
      if (response.kind !== "listing") return false;
      for (const item of response.items) {
        if (item.url !== null || seen.has(item.id)) continue;
        seen.add(item.id);
        result.push({ id: item.id, title: item.title, depth });
        if (item.children > 0 && depth < 31 && !(await visit(item.id, depth + 1))) return false;
      }
      return true;
    }
    return (await visit(null, 0)) ? result : null;
  }

  async function start() {
    const owner = browserTabs.profile()?.id;
    const snapshot = bookmarkableTabs(browserTabs.tabs());
    if (!owner || snapshot.length === 0) return;
    profile = owner;
    pages = snapshot;
    folderName = m.bookmark_all_tabs_default_name();
    selectedParent = "";
    folders = [];
    problem = null;
    open = true;
    loading = true;
    const loaded = await readFolders(owner);
    loading = false;
    if (loaded === null) {
      problem = "load";
      return;
    }
    folders = loaded;
  }

  async function save() {
    if (saving || loading || !profile) return;
    saving = true;
    problem = null;
    const outcome = await saveBookmarkFolder(profile, pages, folderName, selectedParent || null);
    saving = false;
    if (outcome === "saved") open = false;
    else if (outcome === "failed") problem = "save";
  }

  function closed() {
    open = false;
    if (opener?.isConnected) opener.focus();
    opener = null;
  }
</script>

<dialog
  bind:this={dialog}
  class="settings-dialog settings-modal"
  aria-labelledby="bookmark-all-tabs-title"
  aria-describedby="bookmark-all-tabs-description"
  onclick={(event) => {
    if (event.target === dialog && !saving) open = false;
  }}
  onclose={closed}
  oncancel={(event) => {
    event.preventDefault();
    if (!saving) open = false;
  }}
>
  <h2 id="bookmark-all-tabs-title" class="settings-dialog-title">{m.bookmark_all_tabs_title()}</h2>
  <p id="bookmark-all-tabs-description" class="settings-dialog-description">
    {m.bookmark_all_tabs_description({ count: pages.length })}
  </p>
  <form
    onsubmit={(event) => {
      event.preventDefault();
      void save();
    }}
  >
    <div class="settings-dialog-body fields">
      <label>
        <span>{m.bookmark_all_tabs_folder_name()}</span>
        <input bind:this={nameInput} class="ui-control" bind:value={folderName} maxlength="512" />
      </label>
      <label>
        <span>{m.bookmark_all_tabs_location()}</span>
        <select class="ui-control" bind:value={selectedParent} disabled={loading || saving}>
          <option value="">{m.bookmark_all_tabs_top_level()}</option>
          {#each folders as folder (folder.id)}
            <option value={folder.id}
              >{`${"　".repeat(Math.min(folder.depth, 8))}${folder.title}`}</option
            >
          {/each}
        </select>
      </label>
      {#if loading}<p role="status">{m.bookmark_all_tabs_loading()}</p>{/if}
      {#if problem === "load"}
        <p class="error" role="alert">{m.bookmark_all_tabs_load_error()}</p>
      {:else if problem === "save"}
        <p class="error" role="alert">{m.bookmark_all_tabs_save_error()}</p>
      {/if}
    </div>
    <footer>
      <Button onclick={() => (open = false)} disabled={saving}>{m.action_cancel()}</Button>
      <Button
        type="submit"
        variant="primary"
        disabled={loading || problem === "load" || !folderName.trim()}
        pending={saving}
      >
        {m.bookmark_all_tabs_save()}
      </Button>
    </footer>
  </form>
</dialog>

<style>
  .fields {
    display: grid;
    gap: 18px;
  }

  .fields label {
    display: grid;
    gap: 6px;
    min-width: 0;
    color: var(--color-muted);
    font-size: var(--text-label);
    font-weight: 500;
  }

  .fields input,
  .fields select {
    box-sizing: border-box;
    width: 100%;
    min-height: var(--field-height);
    padding: 0 var(--control-inset);
    color: var(--color-text);
    background: var(--color-field);
    border: 0;
    border-radius: var(--radius-field);
    font: inherit;
    font-size: var(--text-label);
    line-height: 16px;
  }

  .fields input:focus,
  .fields select:focus-visible {
    outline: none;
    background: var(--color-field-hover);
    box-shadow: var(--shadow-field-focus);
  }

  .fields input:disabled,
  .fields select:disabled {
    opacity: 0.5;
  }

  .fields input:hover:not(:disabled, :focus),
  .fields select:hover:not(:disabled, :focus-visible) {
    background: var(--color-field-hover);
  }

  @media (forced-colors: active) {
    .fields input,
    .fields select {
      border: 1px solid CanvasText;
    }
  }

  .fields p {
    margin: 0;
    color: var(--color-muted);
    font-size: var(--text-label);
    line-height: 1.6;
  }

  .fields .error {
    color: var(--color-danger);
  }

  .settings-dialog {
    margin: 0;
  }

  footer {
    display: flex;
    justify-content: flex-end;
    gap: 8px;
    margin-top: 28px;
  }
</style>
