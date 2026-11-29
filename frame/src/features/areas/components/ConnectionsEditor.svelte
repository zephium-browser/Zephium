<script lang="ts">
  import * as m from "$shared/i18n/messages";
  import {
    Cancel01Icon,
    Folder01Icon,
    FolderAddIcon,
    GithubIcon,
  } from "@hugeicons/core-free-icons";
  import type { AreaV1_Serialize as Area } from "$shared/ipc/bindings";
  import type { AreasSession } from "$domain/areas";
  import Button from "$shared/ui/Button";
  import Icon from "$shared/ui/Icon";
  import GithubConnect from "./GithubConnect.svelte";
  import WriteNote from "./WriteNote.svelte";
  import type { AreaWrites } from "../lib/area-writes.svelte";
  import { githubLine } from "../lib/github-words";
  import {
    MAX_AREA_FOLDERS,
    addRepo,
    parseRepo,
    repoProblem,
    withoutConnection,
    type RepoProblem,
  } from "../lib/repos";
  import { useGithub } from "../lib/github-session.svelte";
  import { refusalWords } from "../lib/write-words";

  let {
    area,
    writes,
    session,
  }: { area: Area | null; writes: AreaWrites | null; session: AreasSession | null } = $props();

  const github = useGithub();
  const line = $derived(githubLine(github.current));
  let connecting = $state(false);
  $effect(() => {
    if (github.current?.status?.state === "connected") connecting = false;
  });

  const connections = $derived(area?.settings.connections ?? { repos: [], folders: [] });
  let typed = $state("");
  let problem = $state<RepoProblem | null>(null);
  let removing = $state<string | null>(null);
  let picking = $state(false);
  let folderProblem = $state<string | null>(null);
  /** The last change, to make again on what is there now after "Changed elsewhere". */
  let retry = $state<(() => void) | null>(null);

  const REPO_WORDS: Record<RepoProblem, () => string> = {
    shape: m.area_repo_bad,
    duplicate: () => m.area_repo_duplicate({ name: typed.trim() }),
    full: m.area_repos_full,
  };

  async function addTyped(event?: SubmitEvent) {
    event?.preventDefault();
    if (!writes || writes.saving("repos")) return;
    const name = parseRepo(typed);
    problem = repoProblem(name, connections);
    if (problem || !name) return;
    const write = () =>
      writes.write("repos", (now) =>
        repoProblem(name, now.settings.connections)
          ? null
          : [{ connections: addRepo(now.settings.connections, name) }],
      );
    const state = await write();
    retry = state.kind === "conflict" ? () => void write() : null;
    if (state.kind === "applied") typed = "";
  }

  async function remove(id: string) {
    if (!writes) return;
    removing = id;
    const write = () =>
      writes.write("repos", (now) => [
        { connections: withoutConnection(now.settings.connections, id) },
      ]);
    const state = await write();
    retry = state.kind === "conflict" ? () => void write() : null;
    removing = null;
  }

  async function addFolder() {
    if (!writes || !session || !area || picking) return;
    folderProblem = null;
    picking = true;
    const picked = await session.pickFolder(area.space.id);
    picking = false;
    if (!picked.ok) {
      if (picked.error !== "cancelled") folderProblem = refusalWords(picked.error);
      return;
    }
    const folder = picked.folder;
    const state = await writes.write("folders", (now) => {
      const held = now.settings.connections;
      if (held.folders.some((one) => one.path === folder.path)) return null;
      return [{ connections: { ...held, folders: [...held.folders, folder] } }];
    });
    if (state.kind === "applied" && connections.folders.every((one) => one.path !== folder.path))
      folderProblem = m.area_folder_duplicate();
  }

  async function removeFolder(id: string) {
    if (!writes) return;
    removing = id;
    await writes.write("folders", (now) => [
      { connections: withoutConnection(now.settings.connections, id) },
    ]);
    removing = null;
  }
</script>

<div class="view-body" aria-busy={!area || undefined}>
  <div class="block">
    <div class="github" data-state={github.current?.status?.state ?? "checking"}>
      <span class="github-mark" aria-hidden="true"><Icon icon={GithubIcon} size={16} /></span>
      <span class="github-text">
        <span class="github-name">{m.area_github()}</span>
        <span class="github-state">{line}</span>
      </span>
      {#if github.current?.status && github.current.status.state !== "connected" && !connecting}
        <Button size="compact" variant="secondary" onclick={() => (connecting = true)}
          >{github.current.status.state === "paused"
            ? m.github_reconnect()
            : m.area_github_connect()}</Button
        >
      {/if}
    </div>
    {#if connecting && github.current}
      <div class="github-connect">
        <GithubConnect session={github.current} compact oncancel={() => (connecting = false)} />
      </div>
    {/if}
  </div>

  {#if !area}
    <p class="quiet">{session?.error ? m.area_unavailable() : m.area_loading()}</p>
  {:else}
    <div class="block">
      <p class="block-head">{m.area_repos_title()}</p>
      {#if connections.repos.length}
        <ul class="items">
          {#each connections.repos as repo (repo.id)}
            <li class="item" aria-busy={removing === repo.id || undefined}>
              <span class="item-name">{repo.owner}/<b>{repo.repo}</b></span>
              <button
                type="button"
                class="item-remove"
                aria-label={m.area_remove_label({ name: `${repo.owner}/${repo.repo}` })}
                title={m.area_remove_label({ name: `${repo.owner}/${repo.repo}` })}
                disabled={removing !== null}
                onclick={() => void remove(repo.id)}
                ><Icon icon={Cancel01Icon} size={12} strokeWidth={2} /></button
              >
            </li>
          {/each}
        </ul>
      {/if}
      <form class="add" onsubmit={addTyped}>
        <input
          class="add-field"
          data-view-focus
          value={typed}
          placeholder={m.area_repo_placeholder()}
          aria-label={m.area_repo_add_label()}
          aria-invalid={problem !== null || undefined}
          aria-describedby={problem ? "area-repo-problem" : undefined}
          spellcheck="false"
          autocomplete="off"
          autocapitalize="off"
          maxlength={512}
          oninput={(event) => {
            typed = event.currentTarget.value;
            problem = null;
          }}
        />
        <Button
          size="compact"
          type="submit"
          pending={writes?.saving("repos") ?? false}
          disabled={!typed.trim() || !writes}>{m.area_repo_add()}</Button
        >
      </form>
      {#if problem}<p id="area-repo-problem" class="problem" role="alert">
          {REPO_WORDS[problem]()}
        </p>{/if}
      <WriteNote state={writes?.state("repos") ?? null}
        >{#if retry}<button type="button" onclick={() => retry?.()}>{m.area_try_again()}</button
          >{/if}</WriteNote
      >
    </div>

    <div class="block">
      <p class="block-head">{m.area_folders_title()}</p>
      {#if connections.folders.length}
        <ul class="items">
          {#each connections.folders as folder (folder.id)}
            <li class="item" aria-busy={removing === folder.id || undefined}>
              <Icon icon={Folder01Icon} size={14} />
              <span class="item-name" title={folder.path}>{folder.name}</span>
              <button
                type="button"
                class="item-remove"
                aria-label={m.area_remove_label({ name: folder.name })}
                title={m.area_remove_label({ name: folder.name })}
                disabled={removing !== null}
                onclick={() => void removeFolder(folder.id)}
                ><Icon icon={Cancel01Icon} size={12} strokeWidth={2} /></button
              >
            </li>
          {/each}
        </ul>
      {/if}
      {#if connections.folders.length < MAX_AREA_FOLDERS}
        <button
          type="button"
          class="add-folder"
          aria-busy={picking || writes?.saving("folders") || undefined}
          disabled={!writes || picking}
          onclick={() => void addFolder()}
        >
          <Icon icon={FolderAddIcon} size={14} />
          <span>{m.area_folder_add()}</span>
        </button>
      {:else}
        <p class="quiet">{m.area_folders_full()}</p>
      {/if}
      {#if folderProblem}<p class="problem" role="alert">{folderProblem}</p>{/if}
      <WriteNote state={writes?.state("folders") ?? null} />
    </div>
  {/if}
</div>

<style>
  .view-body {
    display: flex;
    flex-direction: column;
    gap: 16px;
    min-height: 0;
    overflow-y: auto;
    overscroll-behavior: contain;
    padding: 8px 12px 14px;
  }

  .block {
    display: flex;
    flex-direction: column;
    gap: 6px;
    min-width: 0;
  }

  .block-head {
    padding-inline: 2px;
    color: var(--color-faint);
    font-size: var(--text-caption);
    font-weight: 550;
    letter-spacing: 0.01em;
  }

  .github {
    display: flex;
    align-items: center;
    gap: 10px;
    min-block-size: 40px;
    padding: 6px 6px 6px 8px;
    border-radius: var(--radius-inset);
    background: var(--row-hover);
  }

  .github-mark {
    display: grid;
    flex: none;
    color: var(--color-muted);
    place-items: center;
  }

  .github[data-state="connected"] .github-mark {
    color: var(--color-text);
  }

  .github-text {
    display: flex;
    flex: 1;
    flex-direction: column;
    min-width: 0;
  }

  .github-name {
    color: var(--color-text);
    font-size: var(--text-body);
    line-height: 18px;
  }

  .github-state {
    overflow: hidden;
    color: var(--color-faint);
    font-size: var(--text-label);
    line-height: 15px;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .github[data-state="paused"] .github-state {
    color: var(--color-warning);
  }

  .github-connect {
    padding: 2px 2px 0;
  }

  .items {
    display: flex;
    flex-direction: column;
    margin: 0;
    padding: 0;
    list-style: none;
  }

  .item {
    display: flex;
    align-items: center;
    gap: 8px;
    min-block-size: 28px;
    padding-inline: 6px 2px;
    border-radius: var(--radius-inset);
    color: var(--color-muted);
    transition:
      background-color var(--motion-instant) var(--ease-out),
      opacity var(--motion-fast) var(--ease-out);
  }

  .item:hover,
  .item:focus-within {
    background: var(--row-hover);
  }

  .item[aria-busy] {
    opacity: 0.5;
  }

  .item-name {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    color: var(--color-text);
    font-size: var(--text-body);
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .item-name b {
    font-weight: 550;
  }

  .item-remove {
    display: grid;
    flex: none;
    inline-size: 22px;
    block-size: 22px;
    padding: 0;
    border: 0;
    border-radius: var(--radius-control-compact);
    background: transparent;
    color: var(--color-faint);
    opacity: 0;
    place-items: center;
    transition:
      opacity var(--motion-fast) var(--ease-out),
      background-color var(--motion-instant) var(--ease-out);
  }

  .item-remove:hover,
  .item-remove:focus-visible {
    outline: none;
    background: var(--row-pressed);
    color: var(--color-text);
    opacity: 1;
  }

  .item:is(:hover, :focus-within) .item-remove {
    opacity: 1;
  }

  .add {
    display: flex;
    gap: 6px;
  }

  .add-field {
    flex: 1;
    min-width: 0;
    block-size: 28px;
    padding-inline: 8px;
    border: 0;
    border-radius: var(--radius-inset);
    background: var(--row-hover);
    box-shadow: var(--row-rim);
    color: var(--color-text);
    font: inherit;
    font-size: var(--text-body);
    outline: none;
    transition:
      background-color var(--motion-fast) var(--ease-out),
      box-shadow var(--motion-fast) var(--ease-out);
  }

  .add-field::placeholder {
    color: var(--color-faint);
  }

  .add-field:focus {
    background: var(--row-active);
    box-shadow: var(--shadow-field-focus);
  }

  .add-folder {
    display: flex;
    align-items: center;
    gap: 8px;
    min-block-size: 28px;
    padding-inline: 6px;
    border: 0;
    border-radius: var(--radius-inset);
    background: transparent;
    color: var(--color-muted);
    font: inherit;
    font-size: var(--text-body);
    text-align: start;
    transition:
      background-color var(--motion-instant) var(--ease-out),
      color var(--motion-instant) var(--ease-out);
  }

  .add-folder:hover,
  .add-folder:focus-visible {
    outline: none;
    background: var(--row-hover);
    color: var(--color-text);
  }

  .add-folder:active {
    background: var(--row-pressed);
  }

  .add-folder[aria-busy] {
    opacity: 0.6;
  }

  .problem {
    padding-inline: 2px;
    color: var(--color-danger);
    font-size: var(--text-label);
    line-height: 16px;
  }

  .quiet {
    padding-inline: 2px;
    color: var(--color-faint);
    font-size: var(--text-label);
  }

  @media (prefers-reduced-motion: reduce) {
    .item,
    .item-remove,
    .add-field,
    .add-folder {
      transition: none;
    }
  }
</style>
