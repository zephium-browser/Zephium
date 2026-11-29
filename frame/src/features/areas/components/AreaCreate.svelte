<script lang="ts">
  import * as m from "$shared/i18n/messages";
  import { Cancel01Icon, Folder01Icon, FolderAddIcon } from "@hugeicons/core-free-icons";
  import type { AreaField, AreaV1_Serialize as Area, FolderConnection } from "$shared/ipc/bindings";
  import type { AreasSession } from "$domain/areas";
  import Button from "$shared/ui/Button";
  import Icon from "$shared/ui/Icon";
  import type { AreaWrites, WriteState } from "../lib/area-writes.svelte";
  import {
    MAX_AREA_FOLDERS,
    addRepo,
    parseRepo,
    repoProblem,
    type RepoName,
    type RepoProblem,
  } from "../lib/repos";
  import { rulesTextFits } from "../lib/rules";
  import { refusalWords, writeWords } from "../lib/write-words";

  let {
    area,
    writes,
    session,
    agents,
    onskip,
    ondone,
  }: {
    area: Area | null;
    writes: AreaWrites | null;
    session: AreasSession | null;
    agents: boolean;
    onskip: () => void;
    ondone: () => void;
  } = $props();

  // Nothing here is connected until the one write at the end lands.
  let repos = $state<RepoName[]>([]);
  let folders = $state<FolderConnection[]>([]);
  let typed = $state("");
  let words = $state("");
  let problem = $state<RepoProblem | null>(null);
  let picking = $state(false);
  let folderProblem = $state<string | null>(null);
  let result = $state<WriteState | null>(null);

  const drafted = $derived({
    repos: repos.map((repo, index) => ({ id: String(index), ...repo })),
    folders,
  });
  const entered = $derived(repos.length > 0 || folders.length > 0 || words.trim().length > 0);
  const saving = $derived(result?.kind === "saving");

  function addTyped(event?: SubmitEvent) {
    event?.preventDefault();
    const name = parseRepo(typed);
    problem = repoProblem(name, drafted);
    if (problem || !name) return;
    repos = [...repos, name];
    typed = "";
  }

  async function addFolder() {
    if (!session || !area || picking) return;
    folderProblem = null;
    picking = true;
    const picked = await session.pickFolder(area.space.id);
    picking = false;
    if (!picked.ok) {
      if (picked.error !== "cancelled") folderProblem = refusalWords(picked.error);
      return;
    }
    if (folders.some((one) => one.path === picked.folder.path))
      folderProblem = m.area_folder_duplicate();
    else folders = [...folders, picked.folder];
  }

  async function finish() {
    if (typed.trim()) addTyped();
    if (problem) return;
    if (!entered) return ondone();
    if (!writes || saving || !rulesTextFits(words)) return;
    result = { kind: "saving" };
    result = await writes.write("start", (now) => {
      const set: AreaField[] = [];
      if (repos.length || folders.length) {
        let connections = { ...now.settings.connections };
        for (const repo of repos)
          if (!repoProblem(repo, connections)) connections = addRepo(connections, repo);
        const known = new Set(connections.folders.map((one) => one.path));
        connections = {
          ...connections,
          folders: [...connections.folders, ...folders.filter((one) => !known.has(one.path))].slice(
            0,
            MAX_AREA_FOLDERS,
          ),
        };
        set.push({ connections });
      }
      if (words.trim()) set.push({ rules: { ...now.settings.rules, text: words.trim() } });
      return set;
    });
    if (result.kind === "applied") ondone();
  }

  const said = $derived(result && result.kind !== "saving" ? writeWords(result) : null);
  const REPO_WORDS: Record<RepoProblem, () => string> = {
    shape: m.area_repo_bad,
    duplicate: () => m.area_repo_duplicate({ name: typed.trim() }),
    full: m.area_repos_full,
  };
</script>

<div class="view-body">
  <p class="lead">{agents ? m.area_start_body() : m.area_start_body_plain()}</p>

  <div class="block">
    <p class="block-head">{m.area_repos_title()}</p>
    {#if repos.length}
      <ul class="items">
        {#each repos as repo, index (`${repo.owner}/${repo.repo}`)}
          <li class="item">
            <span class="item-name">{repo.owner}/<b>{repo.repo}</b></span>
            <button
              type="button"
              class="item-remove"
              aria-label={m.area_remove_label({ name: `${repo.owner}/${repo.repo}` })}
              onclick={() => (repos = repos.filter((_, at) => at !== index))}
              ><Icon icon={Cancel01Icon} size={12} strokeWidth={2} /></button
            >
          </li>
        {/each}
      </ul>
    {/if}
    <form class="add" onsubmit={addTyped}>
      <input
        class="field"
        data-view-focus
        value={typed}
        placeholder={m.area_repo_placeholder()}
        aria-label={m.area_repo_add_label()}
        aria-invalid={problem !== null || undefined}
        spellcheck="false"
        autocomplete="off"
        autocapitalize="off"
        maxlength={512}
        oninput={(event) => {
          typed = event.currentTarget.value;
          problem = null;
        }}
      />
      <Button size="compact" type="submit" disabled={!typed.trim()}>{m.area_repo_add()}</Button>
    </form>
    {#if problem}<p class="problem" role="alert">{REPO_WORDS[problem]()}</p>{/if}
  </div>

  <div class="block">
    <p class="block-head">{m.area_folders_title()}</p>
    {#if folders.length}
      <ul class="items">
        {#each folders as folder (folder.id)}
          <li class="item">
            <Icon icon={Folder01Icon} size={14} />
            <span class="item-name" title={folder.path}>{folder.name}</span>
            <button
              type="button"
              class="item-remove"
              aria-label={m.area_remove_label({ name: folder.name })}
              onclick={() => (folders = folders.filter((one) => one.id !== folder.id))}
              ><Icon icon={Cancel01Icon} size={12} strokeWidth={2} /></button
            >
          </li>
        {/each}
      </ul>
    {/if}
    {#if folders.length < MAX_AREA_FOLDERS}
      <button
        type="button"
        class="add-folder"
        aria-busy={picking || undefined}
        disabled={!area || picking}
        onclick={() => void addFolder()}
      >
        <Icon icon={FolderAddIcon} size={14} />
        <span>{m.area_folder_add()}</span>
      </button>
    {/if}
    {#if folderProblem}<p class="problem" role="alert">{folderProblem}</p>{/if}
  </div>

  <div class="block">
    <label class="block-head" for="area-start-rules">{m.area_section_rules()}</label>
    <textarea
      id="area-start-rules"
      class="field words"
      rows={3}
      value={words}
      placeholder={m.area_rules_placeholder()}
      aria-invalid={!rulesTextFits(words) || undefined}
      oninput={(event) => (words = event.currentTarget.value)}></textarea>
    {#if !rulesTextFits(words)}<p class="problem" role="alert">{m.area_rules_too_long()}</p>{/if}
  </div>

  <div aria-live="polite">
    {#if said}<p class="problem">{m.area_start_failed()} {said.text}</p>{/if}
  </div>
</div>

<div class="foot">
  <Button size="compact" variant="ghost" disabled={saving} onclick={onskip}>{m.area_skip()}</Button>
  <Button
    size="compact"
    variant="primary"
    pending={saving}
    disabled={!area && entered}
    onclick={() => void finish()}>{m.space_done()}</Button
  >
</div>

<style>
  .view-body {
    display: flex;
    flex-direction: column;
    gap: 14px;
    min-height: 0;
    overflow-y: auto;
    overscroll-behavior: contain;
    padding: 4px 12px 8px;
  }

  .lead {
    color: var(--color-muted);
    font-size: var(--text-label);
    line-height: 16px;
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
  }

  .item:hover,
  .item:focus-within {
    background: var(--row-hover);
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
    place-items: center;
  }

  .item-remove:hover,
  .item-remove:focus-visible {
    outline: none;
    background: var(--row-pressed);
    color: var(--color-text);
  }

  .add {
    display: flex;
    gap: 6px;
  }

  .field {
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

  .words {
    block-size: auto;
    min-block-size: 64px;
    padding-block: 6px;
    line-height: 1.4;
    resize: vertical;
  }

  .field::placeholder {
    color: var(--color-faint);
  }

  .field:focus {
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

  .foot {
    display: flex;
    flex: none;
    justify-content: space-between;
    gap: 6px;
    padding: 10px 12px 12px;
  }

  @media (prefers-reduced-motion: reduce) {
    .field {
      transition: none;
    }
  }
</style>
